//! 跨进程的内核同步对象；ID 可经 fork 继承，并非 POSIX 线程锁。
use crate::syscall::syscall;
pub fn mutex_create() -> isize {
    syscall(1010, [0, 0, 0])
}
pub fn mutex_lock(id: usize) -> isize {
    syscall(1011, [id, 0, 0])
}
pub fn mutex_unlock(id: usize) -> isize {
    syscall(1012, [id, 0, 0])
}
pub fn semaphore_create(initial: usize) -> isize {
    syscall(1020, [initial, 0, 0])
}
pub fn semaphore_down(id: usize) -> isize {
    syscall(1021, [id, 0, 0])
}
pub fn semaphore_up(id: usize) -> isize {
    syscall(1022, [id, 0, 0])
}
pub fn condvar_create() -> isize {
    syscall(1030, [0, 0, 0])
}
pub fn condvar_wait(cv: usize, mutex: usize) -> isize {
    syscall(1031, [cv, mutex, 0])
}
pub fn condvar_signal(cv: usize) -> isize {
    syscall(1032, [cv, 0, 0])
}
pub fn condvar_broadcast(cv: usize) -> isize {
    syscall(1033, [cv, 0, 0])
}
/// [yield, preempt, block, wake, idle_wfi, external_claim, rx_bytes, dropped]
pub fn scheduler_stats(out: &mut [usize; 8]) -> isize {
    syscall(1040, [out.as_mut_ptr() as usize, 0, 0])
}
/// 成功返回 0，无令牌立即返回 -1，不加入等待队列。
pub fn semaphore_try_down(id: usize) -> isize {
    syscall(1023, [id, 0, 0])
}
pub fn rwlock_create() -> isize {
    syscall(1050, [0, 0, 0])
}
pub fn rwlock_read(id: usize) -> isize {
    syscall(1051, [id, 0, 0])
}
pub fn rwlock_read_unlock(id: usize) -> isize {
    syscall(1052, [id, 0, 0])
}
pub fn rwlock_write(id: usize) -> isize {
    syscall(1053, [id, 0, 0])
}
pub fn rwlock_write_unlock(id: usize) -> isize {
    syscall(1054, [id, 0, 0])
}
/// 教学诊断：正在排队的写者数。
pub fn rwlock_waiting_writers(id: usize) -> isize {
    syscall(1055, [id, 0, 0])
}
