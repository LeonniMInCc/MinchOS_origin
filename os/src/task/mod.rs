//! Round robin with an independent scheduler on the permanent boot stack.
//! All exits switch here BEFORE dropping user context or guarded kernel stack.
mod context;
mod switch;
mod tcb;
use crate::config::*;
use crate::loader::{get_app_data, num_app};
use crate::mm::memory_set::{self, MemorySet};
use crate::mm::page_table::PteFlags;
use crate::sync::UPSafeCell;
use crate::trap::TrapContext;
use alloc::vec::Vec;
use context::TaskContext;
use switch::__switch;
use tcb::{TaskControlBlock, TaskStatus};
struct Manager {
    tasks: [TaskControlBlock; MAX_APP_NUM],
    count: usize,
    current: usize,
    scheduler: TaskContext,
}
static TASK_MANAGER: UPSafeCell<Manager> = unsafe {
    UPSafeCell::new(Manager {
        tasks: [const { TaskControlBlock::uninit() }; MAX_APP_NUM],
        count: 0,
        current: 0,
        scheduler: TaskContext::zero_init(),
    })
};
pub fn init() {
    let n = num_app();
    assert!(n > 0 && n <= MAX_APP_NUM);
    let mut inner = TASK_MANAGER.exclusive_access();
    inner.count = n;
    inner.current = n - 1;
    for id in 0..n {
        let (mut memory, entry) = MemorySet::from_elf(get_app_data(id), id).unwrap();
        memory.protection_test(id);
        let kernel_sp = memory_set::alloc_kernel_stack(id);
        memory.with_trap(|cx| {
            *cx = TrapContext::app_init_context(
                entry,
                user_stack_range(id).1,
                memory_set::kernel_token(),
                kernel_sp,
                crate::trap::trap_handler as *const () as usize,
            )
        });
        info!(
            "TASK {} satp={:#x} page_table_frames={} context_pa={:#x} kernel_sp={:#x}",
            id,
            memory.token(),
            memory.page_table_frames(),
            memory.physical(TRAP_CONTEXT).unwrap(),
            kernel_sp
        );
        inner.tasks[id] = TaskControlBlock {
            task_status: TaskStatus::Ready,
            task_cx: TaskContext::goto_trap_return(kernel_sp),
            memory: Some(memory),
        };
    }
    info!("GUARDS and supervisor mappings PASS");
    info!("COPY protection PASS");
    info!("任务管理器就绪：{} 个任务，各自拥有独立地址空间", n);
}
pub fn current_task_id() -> usize {
    TASK_MANAGER.exclusive_access().current
}
pub fn current_user_token() -> usize {
    let inner = TASK_MANAGER.exclusive_access();
    inner.tasks[inner.current].memory.as_ref().unwrap().token()
}
pub fn with_current_trap<R>(f: impl FnOnce(&mut TrapContext) -> R) -> R {
    let mut inner = TASK_MANAGER.exclusive_access();
    let id = inner.current;
    inner.tasks[id].memory.as_mut().unwrap().with_trap(f)
}
pub fn read_user(id: usize, start: usize, len: usize) -> Option<Vec<u8>> {
    let inner = TASK_MANAGER.exclusive_access();
    if id != inner.current {
        return None;
    }
    inner.tasks[id]
        .memory
        .as_ref()?
        .user_bytes(id, start, len, PteFlags::R)
}
/// Report actual translated MARK page from the user's single write buffer.
pub fn report_mark(bytes: &[u8]) {
    let Ok(text) = core::str::from_utf8(bytes) else {
        return;
    };
    let id = current_task_id();
    if !(1..=3).contains(&id) {
        return;
    }
    let Some((_, tail)) = text.split_once("MARK @ 0x") else {
        return;
    };
    let Some(va) = tail
        .split_whitespace()
        .next()
        .and_then(|s| usize::from_str_radix(s, 16).ok())
    else {
        return;
    };
    let inner = TASK_MANAGER.exclusive_access();
    let pa = inner.tasks[id]
        .memory
        .as_ref()
        .unwrap()
        .physical(va)
        .unwrap();
    info!(
        "ISOLATION {} va={:#x} ppn={:#x}",
        (b'A' + id as u8 - 1) as char,
        va,
        pa / PAGE_SIZE
    );
}
fn to_scheduler(status: TaskStatus) {
    memory_set::assert_sum_off();
    let (current, scheduler) = {
        let mut inner = TASK_MANAGER.exclusive_access();
        let id = inner.current;
        inner.tasks[id].task_status = status;
        (&raw mut inner.tasks[id].task_cx, &raw const inner.scheduler)
    };
    // All references/RefMut guards end before switching. Slots are static.
    unsafe {
        __switch(current, scheduler);
    }
}
pub fn suspend_current_and_run_next() {
    to_scheduler(TaskStatus::Ready);
}
pub fn exit_current_and_run_next() -> ! {
    to_scheduler(TaskStatus::Exited);
    unreachable!("exited task resumed")
}
pub fn run_first_task() -> ! {
    loop {
        let pair = {
            let mut inner = TASK_MANAGER.exclusive_access();
            let count = inner.count;
            for id in 0..count {
                if inner.tasks[id].task_status == TaskStatus::Exited {
                    // We are on the boot stack, not on any task's stack/context.
                    drop(inner.tasks[id].memory.take());
                    memory_set::free_kernel_stack(id);
                    inner.tasks[id].task_status = TaskStatus::UnInit;
                    info!("REAP task={} on scheduler stack", id);
                }
            }
            let next = (1..=count)
                .map(|i| (inner.current + i) % count)
                .find(|&id| inner.tasks[id].task_status == TaskStatus::Ready);
            next.map(|id| {
                inner.current = id;
                inner.tasks[id].task_status = TaskStatus::Running;
                (&raw mut inner.scheduler, &raw const inner.tasks[id].task_cx)
            })
        };
        let Some((scheduler, next)) = pair else {
            info!("没有就绪任务了，全部执行完毕，关机");
            crate::mm::audit();
            crate::sbi::shutdown(false);
        };
        unsafe {
            __switch(scheduler, next);
        }
    }
}
