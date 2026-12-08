//! Ready queue and idle control flow on permanent boot stack.
mod context;
mod pid;
mod switch;
mod tcb;
use crate::{
    mm::{
        memory_set::{self},
        page_table::PteFlags,
    },
    sync::UPSafeCell,
    trap::TrapContext,
};
use alloc::{collections::VecDeque, sync::Arc, vec::Vec};
use context::TaskContext;
use switch::__switch;
use tcb::{TaskControlBlock, TaskStatus};
struct Processor {
    current: Option<Arc<TaskControlBlock>>,
    idle: TaskContext,
}
static PROCESSOR: UPSafeCell<Processor> = unsafe {
    UPSafeCell::new(Processor {
        current: None,
        idle: TaskContext::zero_init(),
    })
};
static READY: UPSafeCell<VecDeque<Arc<TaskControlBlock>>> =
    unsafe { UPSafeCell::new(VecDeque::new()) };
static INITPROC: UPSafeCell<Option<Arc<TaskControlBlock>>> = unsafe { UPSafeCell::new(None) };
fn current() -> Arc<TaskControlBlock> {
    Arc::clone(PROCESSOR.exclusive_access().current.as_ref().unwrap())
}
pub fn init() {
    let init =
        TaskControlBlock::new(crate::loader::get_app_by_name("initproc").expect("initproc ELF"));
    assert_eq!(init.pid.0, 0);
    let token = init
        .inner
        .exclusive_access()
        .memory
        .as_ref()
        .unwrap()
        .token();
    for bytes in [
        &b"bad ELF"[..],
        &crate::loader::get_app_by_name("initproc").unwrap()[..32],
    ] {
        assert!(init.exec(bytes).is_err());
        assert_eq!(
            init.inner
                .exclusive_access()
                .memory
                .as_ref()
                .unwrap()
                .token(),
            token
        );
        assert_eq!(init.pid.0, 0);
    }
    // Reject a later segment after the new root, context and earlier segments exist.
    let mut corrupt = crate::loader::get_app_by_name("initproc").unwrap().to_vec();
    let phoff = u64::from_le_bytes(corrupt[32..40].try_into().unwrap()) as usize;
    let phnum = u16::from_le_bytes(corrupt[56..58].try_into().unwrap()) as usize;
    let mut loads = 0;
    for i in 0..phnum {
        let off = phoff + i * 56;
        if u32::from_le_bytes(corrupt[off..off + 4].try_into().unwrap()) == 1 {
            loads += 1;
            if loads == 2 {
                corrupt[off + 4..off + 8].copy_from_slice(&7u32.to_le_bytes());
                break;
            }
        }
    }
    assert_eq!(loads, 2);
    let usage = crate::mm::usage();
    let top = init.kernel_stack.top;
    assert!(init.exec(&corrupt).is_err());
    assert_eq!(crate::mm::usage(), usage);
    assert_eq!(
        init.inner
            .exclusive_access()
            .memory
            .as_ref()
            .unwrap()
            .token(),
        token
    );
    assert_eq!(init.kernel_stack.top, top);
    drop(corrupt);
    info!("exec malformed ELF transaction PASS");
    info!("initproc 已创建，pid = 0");
    *INITPROC.exclusive_access() = Some(Arc::clone(&init));
    READY.exclusive_access().push_back(init);
}
pub fn current_task_id() -> usize {
    current().pid.0
}
pub fn current_user_token() -> usize {
    current()
        .inner
        .exclusive_access()
        .memory
        .as_ref()
        .unwrap()
        .token()
}
pub fn with_current_trap<R>(f: impl FnOnce(&mut TrapContext) -> R) -> R {
    current()
        .inner
        .exclusive_access()
        .memory
        .as_mut()
        .unwrap()
        .with_trap(f)
}
pub fn read_user(id: usize, start: usize, len: usize) -> Option<Vec<u8>> {
    let task = current();
    if id != task.pid.0 {
        return None;
    }
    let result =
        task.inner
            .exclusive_access()
            .memory
            .as_ref()?
            .user_bytes(id, start, len, PteFlags::R);
    result
}
pub fn fork_current() -> isize {
    let Ok(child) = current().fork() else {
        return -1;
    };
    let pid = child.pid.0;
    READY.exclusive_access().push_back(child);
    pid as isize
}
pub fn exec_current(elf: &[u8]) -> isize {
    if current().exec(elf).is_ok() {
        0
    } else {
        -1
    }
}
pub fn waitpid(pid: isize, ptr: usize, flags: usize) -> isize {
    if pid < -1 || flags & !1 != 0 {
        return -1;
    }
    let task = current();
    let mut inner = task.inner.exclusive_access();
    let matches = |child: &Arc<TaskControlBlock>| pid == -1 || child.pid.0 == pid as usize;
    if !inner.children.iter().any(matches) {
        return -1;
    }
    // Validate even when child is alive; null is not a special pointer in this API.
    if inner
        .memory
        .as_ref()
        .unwrap()
        .user_bytes(task.pid.0, ptr, 4, PteFlags::W)
        .is_none()
    {
        return -1;
    }
    let Some(index) = inner
        .children
        .iter()
        .position(|c| matches(c) && c.inner.exclusive_access().status == TaskStatus::Zombie)
    else {
        return if flags == 1 { 0 } else { -2 };
    };
    let code = inner.children[index].inner.exclusive_access().exit_code;
    inner
        .memory
        .as_mut()
        .unwrap()
        .write_user(task.pid.0, ptr, &code.to_ne_bytes())
        .unwrap();
    let child = inner.children.remove(index);
    assert_eq!(Arc::strong_count(&child), 1, "reaping referenced PCB");
    child.pid.0 as isize
}
fn to_idle(status: TaskStatus, code: i32) {
    memory_set::assert_sum_off();
    let (context, idle) = {
        let processor = PROCESSOR.exclusive_access();
        let task = processor.current.as_ref().unwrap();
        let mut inner = task.inner.exclusive_access();
        inner.status = status;
        inner.exit_code = code;
        (&raw mut inner.context, &raw const processor.idle)
    };
    // No Arc or RefMut lives on a suspended/abandoned task stack.
    unsafe {
        __switch(context, idle);
    }
}
pub fn suspend_current_and_run_next() {
    to_idle(TaskStatus::Ready, 0);
}
pub fn exit_current_and_run_next(code: i32) -> ! {
    to_idle(TaskStatus::Zombie, code);
    unreachable!("zombie resumed")
}
pub fn run_first_task() -> ! {
    loop {
        let task = READY.exclusive_access().pop_front();
        let Some(task) = task else {
            info!("就绪队列已空，全部进程执行完毕");
            drop(INITPROC.exclusive_access().take());
            *READY.exclusive_access() = VecDeque::new();
            pid::audit();
            crate::mm::audit();
            crate::sbi::shutdown(false);
        };
        let next = {
            let mut inner = task.inner.exclusive_access();
            inner.status = TaskStatus::Running;
            &raw const inner.context
        };
        let idle = {
            let mut p = PROCESSOR.exclusive_access();
            p.current = Some(task);
            &raw mut p.idle
        };
        unsafe {
            __switch(idle, next);
        }
        let task = PROCESSOR.exclusive_access().current.take().unwrap();
        let mut inner = task.inner.exclusive_access();
        if inner.status == TaskStatus::Ready {
            drop(inner);
            READY.exclusive_access().push_back(task);
        } else {
            assert_eq!(inner.status, TaskStatus::Zombie);
            // Back on boot stack under kernel satp: release entire user page table now.
            drop(core::mem::take(&mut inner.fd_table));
            drop(inner.memory.take());
            if task.pid.0 != 0 && !inner.children.is_empty() {
                let foster = INITPROC.exclusive_access().as_ref().unwrap().clone();
                let mut foster_inner = foster.inner.exclusive_access();
                for child in core::mem::take(&mut inner.children) {
                    child.inner.exclusive_access().parent = Some(Arc::downgrade(&foster));
                    foster_inner.children.push(child);
                }
            }
            info!(
                "EXIT pid={} code={} user frames released on idle",
                task.pid.0, inner.exit_code
            );
        }
    }
}
/// Clone the Arc, then RELEASE RefMut before a file may yield.
pub fn fd_to_file(fd: usize) -> Option<Arc<dyn crate::fs::File>> {
    let task = current();
    let inner = task.inner.exclusive_access();
    inner.fd_table.get(fd)?.clone()
}
pub fn validate_buffer(address: usize, len: usize, flags: PteFlags) -> Option<Vec<u8>> {
    let task = current();
    let inner = task.inner.exclusive_access();
    inner
        .memory
        .as_ref()?
        .user_bytes(task.pid.0, address, len, flags)
}
pub fn write_buffer(address: usize, bytes: &[u8]) -> Option<()> {
    let task = current();
    let mut inner = task.inner.exclusive_access();
    inner
        .memory
        .as_mut()?
        .write_user(task.pid.0, address, bytes)
}
pub fn dup(fd: usize) -> isize {
    let task = current();
    let mut inner = task.inner.exclusive_access();
    let Some(file) = inner.fd_table.get(fd).and_then(|f| f.clone()) else {
        return -1;
    };
    if let Some(index) = inner.fd_table.iter().position(Option::is_none) {
        inner.fd_table[index] = Some(file);
        index as isize
    } else if inner.fd_table.len() < 64 {
        inner.fd_table.push(Some(file));
        (inner.fd_table.len() - 1) as isize
    } else {
        -1
    }
}
/// dup2 validates old first, including old == new; replacement drops the old end.
pub fn dup2(old: usize, new: usize) -> isize {
    if new >= 64 {
        return -1;
    }
    let task = current();
    let mut inner = task.inner.exclusive_access();
    let Some(file) = inner.fd_table.get(old).and_then(Clone::clone) else {
        return -1;
    };
    if inner.fd_table.len() <= new {
        inner.fd_table.resize_with(new + 1, || None);
    }
    inner.fd_table[new] = Some(file);
    new as isize
}
/// Validate all eight output bytes first. Allocate on a candidate table and publish
/// only after both slots and the user write succeed: errors change neither table
/// length nor any descriptor and never expose half a pipe.
pub fn pipe(address: usize) -> isize {
    let task = current();
    let mut inner = task.inner.exclusive_access();
    if inner
        .memory
        .as_ref()
        .unwrap()
        .user_bytes(task.pid.0, address, 8, PteFlags::W)
        .is_none()
    {
        return -1;
    }
    let mut table = inner.fd_table.clone();
    let mut fds = [0i32; 2];
    let (reader, writer) = crate::pipe::make_pipe();
    for (i, file) in [reader, writer].into_iter().enumerate() {
        let fd = if let Some(fd) = table.iter().position(Option::is_none) {
            fd
        } else if table.len() < 64 {
            table.push(None);
            table.len() - 1
        } else {
            return -1;
        };
        table[fd] = Some(file);
        fds[i] = fd as i32;
    }
    let mut output = [0u8; 8];
    output[..4].copy_from_slice(&fds[0].to_ne_bytes());
    output[4..].copy_from_slice(&fds[1].to_ne_bytes());
    if inner
        .memory
        .as_mut()
        .unwrap()
        .write_user(task.pid.0, address, &output)
        .is_none()
    {
        return -1;
    }
    inner.fd_table = table;
    0
}
pub fn close(fd: usize) -> isize {
    let task = current();
    let mut inner = task.inner.exclusive_access();
    match inner.fd_table.get_mut(fd) {
        Some(slot) if slot.is_some() => {
            *slot = None;
            0
        }
        _ => -1,
    }
}
