//! 协作式任务系统调用。
pub fn sys_exit(code: i32) -> ! {
    crate::task::exit_current_and_run_next(code)
}
pub fn sys_yield() -> isize {
    crate::task::suspend_current_and_run_next();
    0
}
/// QEMU virt 的 timebase 为 10 MHz；保留第3章 syscall 169 返回毫秒的接口。
/// SBI TIME 是设置闹钟而非读时钟，不可拿来读时间。
pub fn sys_get_time() -> isize {
    (crate::timer::get_time() / (crate::timer::CLOCK_FREQ / 1000)) as isize
}
