//! 单核、内核不可抢占的轮转。yield / exit / 时钟共用 schedule_next。
use crate::config::*;
use crate::sync::UPSafeCell;
use crate::trap::TrapContext;
use core::arch::{asm, global_asm};
use core::mem::size_of;

global_asm!(include_str!("switch.S"));

/// 普通函数调用只保存 callee-saved；用户寄存器留在各自 TrapContext。
#[repr(C)]
#[derive(Clone, Copy)]
struct TaskContext {
    ra: usize,
    sp: usize,
    s: [usize; 12],
}
const _: () = assert!(size_of::<TaskContext>() == 14 * 8);

#[derive(Clone, Copy, PartialEq)]
enum Status {
    Ready,
    Running,
    Exited,
}
#[derive(Clone, Copy)]
struct Task {
    context: TaskContext,
    status: Status,
    preemptions: usize,
    yields: usize,
}
const EMPTY: Task = Task {
    context: TaskContext {
        ra: 0,
        sp: 0,
        s: [0; 12],
    },
    status: Status::Exited,
    preemptions: 0,
    yields: 0,
};
struct Manager {
    tasks: [Task; MAX_APP_NUM],
    count: usize,
    current: usize,
    switches: usize,
}
// SAFETY: 单 hart，S 态中断关闭；不会在借用存活时切换。
static MANAGER: UPSafeCell<Manager> = unsafe {
    UPSafeCell::new(Manager {
        tasks: [EMPTY; MAX_APP_NUM],
        count: 0,
        current: 0,
        switches: 0,
    })
};
#[repr(align(4096))]
struct Stacks<const N: usize>([[u8; N]; MAX_APP_NUM]);
static mut KSTACKS: Stacks<KERNEL_STACK_SIZE> = Stacks([[0; KERNEL_STACK_SIZE]; MAX_APP_NUM]);
static mut USTACKS: Stacks<USER_STACK_SIZE> = Stacks([[0; USER_STACK_SIZE]; MAX_APP_NUM]);

fn user_bottom(id: usize) -> usize {
    // addr_of! 不创建静态可变引用。
    unsafe { core::ptr::addr_of!(USTACKS.0) as usize + id * USER_STACK_SIZE }
}
fn kernel_top(id: usize) -> usize {
    unsafe { core::ptr::addr_of!(KSTACKS.0) as usize + (id + 1) * KERNEL_STACK_SIZE }
}
fn base(id: usize) -> usize {
    APP_BASE_ADDRESS + id * APP_SIZE_LIMIT
}

extern "C" {
    static _num_app: usize;
    static ekernel: u8;
    fn __restore();
    fn __switch(current: *mut TaskContext, next: *const TaskContext);
}

pub fn init() {
    assert!(
        (&raw const ekernel as usize) <= APP_BASE_ADDRESS,
        "内核与用户槽重叠"
    );
    let mut m = MANAGER.exclusive_access();
    // SAFETY: build.rs 提供计数和 N+1 地址表。首次运行前，所有槽均无人使用。
    unsafe {
        let table = &raw const _num_app;
        m.count = table.read_volatile();
        assert!(m.count > 0 && m.count <= MAX_APP_NUM);
        for id in 0..m.count {
            let start = table.add(id + 1).read();
            let end = table.add(id + 2).read();
            let size = end.checked_sub(start).expect("倒序程序表");
            assert!(size <= APP_SIZE_LIMIT);
            core::ptr::write_bytes(base(id) as *mut u8, 0, APP_SIZE_LIMIT);
            core::ptr::copy_nonoverlapping(start as *const u8, base(id) as *mut u8, size);
            let sp = kernel_top(id) - size_of::<TrapContext>();
            (sp as *mut TrapContext).write(TrapContext::app_init_context(
                base(id),
                user_bottom(id) + USER_STACK_SIZE,
            ));
            m.tasks[id] = Task {
                context: TaskContext {
                    ra: __restore as *const () as usize,
                    sp,
                    s: [0; 12],
                },
                status: Status::Ready,
                preemptions: 0,
                yields: 0,
            };
            info!(
                "装载任务 {}：base={:#x}, size={}, ksp={:#x}, usp={:#x}",
                id,
                base(id),
                size,
                sp,
                user_bottom(id) + USER_STACK_SIZE
            );
        }
        asm!("fence.i");
    }
    info!("任务管理器就绪：{} 个任务，抢占式轮转调度", m.count);
}

/// 仅允许当前任务自己的槽或用户栈；不意味着没有分页时已有硬件隔离。
pub fn is_user_accessible(start: usize, len: usize) -> bool {
    let Some(end) = start.checked_add(len) else {
        return false;
    };
    let id = MANAGER.exclusive_access().current;
    (start >= base(id) && end <= base(id) + APP_SIZE_LIMIT)
        || (start >= user_bottom(id) && end <= user_bottom(id) + USER_STACK_SIZE)
}

pub fn run_first() -> ! {
    let next = {
        let mut m = MANAGER.exclusive_access();
        m.tasks[0].status = Status::Running;
        &m.tasks[0].context as *const TaskContext
    };
    let mut boot = EMPTY.context;
    // SAFETY: next 已初始化，启动栈上下文不会再次调度。
    unsafe {
        __switch(&mut boot, next);
    }
    unreachable!()
}

pub fn suspend_current_and_run_next() {
    {
        let mut m = MANAGER.exclusive_access();
        let id = m.current;
        m.tasks[id].yields += 1;
    }
    schedule_next(Status::Ready);
}
pub fn preempt_current_and_run_next() {
    {
        let mut m = MANAGER.exclusive_access();
        let id = m.current;
        m.tasks[id].preemptions += 1;
    }
    schedule_next(Status::Ready);
}
pub fn exit_current_and_run_next(code: i32) -> ! {
    let (id, preemptions, yields) = {
        let m = MANAGER.exclusive_access();
        let id = m.current;
        (id, m.tasks[id].preemptions, m.tasks[id].yields)
    };
    info!("统计 task={} preempt={} yield={}", id, preemptions, yields);
    info!("任务 {} 退出，退出码 {}", id, code);
    schedule_next(Status::Exited);
    unreachable!("退出的任务不能恢复")
}

fn schedule_next(status: Status) {
    debug_assert_eq!(
        crate::csr::sstatus::read() & crate::csr::sstatus_bits::SIE,
        0
    );
    let (current, next) = {
        let mut m = MANAGER.exclusive_access();
        let old = m.current;
        m.tasks[old].status = status;
        let next = (1..=m.count)
            .map(|step| (old + step) % m.count)
            .find(|&id| m.tasks[id].status == Status::Ready);
        let Some(next) = next else {
            info!("总切换次数：{}（不含启动及同任务继续）", m.switches);
            info!("没有就绪任务了，全部执行完毕，关机");
            drop(m);
            crate::sbi::shutdown(false);
        };
        m.tasks[next].status = Status::Running;
        if next == old {
            return;
        }
        m.current = next;
        m.switches += 1;
        info!("switch {} -> {} (#{} )", old, next, m.switches);
        (
            &mut m.tasks[old].context as *mut TaskContext,
            &m.tasks[next].context as *const TaskContext,
        )
    };
    // SAFETY: 静态地址；RefMut 已释放；没有其他 hart 或 S 态抢占。
    unsafe {
        __switch(current, next);
    }
}
