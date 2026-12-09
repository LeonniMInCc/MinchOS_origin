//! 跨进程同步调用。获取对象后必须释放全局表的借用再睡眠。
use crate::sync::{create_mutex, get_mutex};

pub fn sys_mutex_create() -> isize {
    create_mutex()
}
pub fn sys_mutex_lock(id: usize) -> isize {
    let Some(lock) = get_mutex(id) else {
        return -1;
    };
    lock.lock();
    0
}
pub fn sys_mutex_unlock(id: usize) -> isize {
    let Some(lock) = get_mutex(id) else {
        return -1;
    };
    if lock.unlock() {
        0
    } else {
        -1
    }
}
pub fn sys_semaphore_create(initial: usize) -> isize {
    crate::sync::create_semaphore(initial)
}
pub fn sys_semaphore_down(id: usize) -> isize {
    let Some(sem) = crate::sync::get_semaphore(id) else {
        return -1;
    };
    sem.down();
    0
}
pub fn sys_semaphore_up(id: usize) -> isize {
    let Some(sem) = crate::sync::get_semaphore(id) else {
        return -1;
    };
    if sem.up() {
        0
    } else {
        -1
    }
}
pub fn sys_condvar_create() -> isize {
    crate::sync::create_condvar()
}
pub fn sys_condvar_wait(cv: usize, mutex: usize) -> isize {
    let (Some(cv), Some(mutex)) = (crate::sync::get_condvar(cv), get_mutex(mutex)) else {
        return -1;
    };
    if cv.wait(&mutex) {
        0
    } else {
        -1
    }
}
pub fn sys_condvar_signal(id: usize) -> isize {
    let Some(cv) = crate::sync::get_condvar(id) else {
        return -1;
    };
    cv.signal();
    0
}
pub fn sys_condvar_broadcast(id: usize) -> isize {
    let Some(cv) = crate::sync::get_condvar(id) else {
        return -1;
    };
    cv.broadcast() as isize
}
pub fn sys_semaphore_try_down(id: usize) -> isize {
    let Some(sem) = crate::sync::get_semaphore(id) else {
        return -1;
    };
    if sem.try_down() {
        0
    } else {
        -1
    }
}
pub fn sys_rwlock_create() -> isize {
    crate::sync::create_rwlock()
}
pub fn sys_rwlock(id: usize, op: usize) -> isize {
    let Some(lock) = crate::sync::get_rwlock(id) else {
        return -1;
    };
    match op {
        1051 => {
            lock.read();
            0
        }
        1052 => {
            if lock.read_unlock() {
                0
            } else {
                -1
            }
        }
        1053 => {
            lock.write();
            0
        }
        1054 => {
            if lock.write_unlock() {
                0
            } else {
                -1
            }
        }
        1055 => lock.waiting_writers() as isize,
        _ => -1,
    }
}
