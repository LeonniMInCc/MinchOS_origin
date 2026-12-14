//! 系统级同步对象，fork 继承 ID。对象在正常关机时统一释放。
//! 本章不跟踪锁的所有者；任何持有 ID 的进程均可 unlock。
use super::{UPSafeCell, WaitQueue};
use alloc::sync::Arc;
use alloc::vec::Vec;

const MAX_OBJECTS: usize = 256;

pub struct Mutex {
    locked: UPSafeCell<bool>,
    waiters: WaitQueue,
}
impl Mutex {
    fn new() -> Self {
        Self {
            // SAFETY: 单核且内核不可抢占。
            locked: unsafe { UPSafeCell::new(false) },
            waiters: WaitQueue::new(),
        }
    }
    pub fn lock(&self) {
        loop {
            {
                let mut locked = self.locked.exclusive_access();
                if !*locked {
                    *locked = true;
                    return;
                }
            }
            // 醒来只表示有机会，锁可能已被另一个进程抢走，必须重试。
            self.waiters.wait("lock");
        }
    }
    pub fn unlock(&self) -> bool {
        {
            let mut locked = self.locked.exclusive_access();
            if !*locked {
                return false;
            }
            *locked = false;
        }
        self.waiters.notify_one();
        true
    }
}

// SAFETY: 所有表访问都在单核不可抢占的短作用域内完成。
static MUTEXES: UPSafeCell<Vec<Arc<Mutex>>> = unsafe { UPSafeCell::new(Vec::new()) };

pub fn create_mutex() -> isize {
    let mut table = MUTEXES.exclusive_access();
    if table.len() == MAX_OBJECTS {
        return -1;
    }
    let id = table.len();
    table.push(Arc::new(Mutex::new()));
    id as isize
}
pub fn get_mutex(id: usize) -> Option<Arc<Mutex>> {
    MUTEXES.exclusive_access().get(id).cloned()
}
/// 仅在所有进程退出、等待队列均为空后调用。
pub fn clear_objects() {
    assert_eq!(crate::task::blocked_count(), 0);
    *MUTEXES.exclusive_access() = Vec::new();
    *SEMAPHORES.exclusive_access() = Vec::new();
    *CONDVARS.exclusive_access() = Vec::new();
    *RWLOCKS.exclusive_access() = Vec::new();
}
/// 负计数的绝对值等于等待者数；up 将令牌直接交给队首。
pub struct Semaphore {
    count: UPSafeCell<isize>,
    waiters: WaitQueue,
}
impl Semaphore {
    fn new(initial: isize) -> Self {
        Self {
            // SAFETY: 单核不可抢占。
            count: unsafe { UPSafeCell::new(initial) },
            waiters: WaitQueue::new(),
        }
    }
    pub fn try_down(&self) -> bool {
        let mut count = self.count.exclusive_access();
        if *count <= 0 {
            return false;
        }
        *count -= 1;
        true
    }
    pub fn down(&self) {
        let sleep = {
            let mut count = self.count.exclusive_access();
            *count -= 1; // 同时等待者至多 MAX_PROCESS_NUM，不可能减到 MIN。
            *count < 0
        };
        if sleep {
            self.waiters.wait("sem");
        }
    }
    pub fn up(&self) -> bool {
        let wake = {
            let mut count = self.count.exclusive_access();
            let Some(next) = count.checked_add(1) else {
                return false;
            };
            *count = next;
            next <= 0
        };
        if wake {
            assert!(self.waiters.notify_one());
        }
        true
    }
}
// SAFETY: 所有访问发生在单核、不可抢占内核。
static SEMAPHORES: UPSafeCell<Vec<Arc<Semaphore>>> = unsafe { UPSafeCell::new(Vec::new()) };
pub fn create_semaphore(initial: usize) -> isize {
    let Ok(initial) = isize::try_from(initial) else {
        return -1;
    };
    let mut table = SEMAPHORES.exclusive_access();
    if table.len() == MAX_OBJECTS {
        return -1;
    }
    let id = table.len();
    table.push(Arc::new(Semaphore::new(initial)));
    id as isize
}
pub fn get_semaphore(id: usize) -> Option<Arc<Semaphore>> {
    SEMAPHORES.exclusive_access().get(id).cloned()
}
pub struct Condvar {
    waiters: WaitQueue,
}
impl Condvar {
    fn new() -> Self {
        Self {
            waiters: WaitQueue::new(),
        }
    }
    pub fn wait(&self, mutex: &Mutex) -> bool {
        // unlock 不会调度；SIE=0，直到 wait 入队且阻塞都不会被打断。
        if !mutex.unlock() {
            return false;
        }
        self.waiters.wait("condvar");
        mutex.lock();
        true
    }
    pub fn signal(&self) {
        self.waiters.notify_one();
    }
    pub fn broadcast(&self) -> usize {
        self.waiters.notify_all()
    }
}
// SAFETY: 单核不可抢占。
static CONDVARS: UPSafeCell<Vec<Arc<Condvar>>> = unsafe { UPSafeCell::new(Vec::new()) };
pub fn create_condvar() -> isize {
    let mut table = CONDVARS.exclusive_access();
    if table.len() == MAX_OBJECTS {
        return -1;
    }
    let id = table.len();
    table.push(Arc::new(Condvar::new()));
    id as isize
}
pub fn get_condvar(id: usize) -> Option<Arc<Condvar>> {
    CONDVARS.exclusive_access().get(id).cloned()
}

struct RwState {
    readers: usize,
    writer: bool,
    waiting_writers: usize,
}
/// 写者优先：有写者排队后，新读者必须等待。写锁通过队列直接移交。
pub struct RwLock {
    state: UPSafeCell<RwState>,
    readers: WaitQueue,
    writers: WaitQueue,
}
impl RwLock {
    fn new() -> Self {
        Self {
            // SAFETY: 单核不可抢占。
            state: unsafe {
                UPSafeCell::new(RwState {
                    readers: 0,
                    writer: false,
                    waiting_writers: 0,
                })
            },
            readers: WaitQueue::new(),
            writers: WaitQueue::new(),
        }
    }
    pub fn read(&self) {
        loop {
            {
                let mut state = self.state.exclusive_access();
                if !state.writer && state.waiting_writers == 0 {
                    state.readers += 1;
                    return;
                }
            }
            self.readers.wait("rwread");
        }
    }
    pub fn write(&self) {
        {
            let mut state = self.state.exclusive_access();
            if !state.writer && state.readers == 0 && state.waiting_writers == 0 {
                state.writer = true;
                return;
            }
            state.waiting_writers += 1;
        }
        self.writers.wait("rwwrite");
        // unlock 已保留 writer=true 给队首，醒来即拥有写权限。
    }
    fn grant_next(&self) {
        let writer = {
            let mut state = self.state.exclusive_access();
            if state.readers != 0 {
                return;
            }
            state.writer = state.waiting_writers != 0;
            if state.writer {
                state.waiting_writers -= 1;
            }
            state.writer
        };
        if writer {
            assert!(self.writers.notify_one());
        } else {
            self.readers.notify_all();
        }
    }
    pub fn read_unlock(&self) -> bool {
        {
            let mut state = self.state.exclusive_access();
            if state.readers == 0 {
                return false;
            }
            state.readers -= 1;
            if state.readers != 0 {
                return true;
            }
        }
        self.grant_next();
        true
    }
    pub fn write_unlock(&self) -> bool {
        {
            let mut state = self.state.exclusive_access();
            if !state.writer {
                return false;
            }
            state.writer = false;
        }
        self.grant_next();
        true
    }
    pub fn waiting_writers(&self) -> usize {
        self.state.exclusive_access().waiting_writers
    }
}
// SAFETY: 单核不可抢占。
static RWLOCKS: UPSafeCell<Vec<Arc<RwLock>>> = unsafe { UPSafeCell::new(Vec::new()) };
pub fn create_rwlock() -> isize {
    let mut table = RWLOCKS.exclusive_access();
    if table.len() == MAX_OBJECTS {
        return -1;
    }
    let id = table.len();
    table.push(Arc::new(RwLock::new()));
    id as isize
}
pub fn get_rwlock(id: usize) -> Option<Arc<RwLock>> {
    RWLOCKS.exclusive_access().get(id).cloned()
}
