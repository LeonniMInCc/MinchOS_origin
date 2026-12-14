#![no_std]
#![no_main]
#[macro_use]
extern crate user_lib;
use user_lib::sync::*;
use user_lib::{close, fork, lseek, open, read, waitpid, write, yield_now, CREATE, RDWR, TRUNC};
fn get(fd: usize) -> u8 {
    assert_eq!(lseek(fd, 0, 0), 0);
    let mut b = [0];
    assert_eq!(read(fd, &mut b), 1);
    b[0]
}
fn put(fd: usize, value: u8) {
    assert_eq!(lseek(fd, 0, 0), 0);
    assert_eq!(write(fd, &[value]), 1);
}
#[no_mangle]
pub fn main() -> i32 {
    let mutex = mutex_create() as usize;
    let fd = open("barg-state", CREATE | RDWR | TRUNC);
    assert!(fd >= 0);
    let fd = fd as usize;
    put(fd, 0);
    assert_eq!(mutex_lock(mutex), 0);
    let mut before = [0; 8];
    assert_eq!(scheduler_stats(&mut before), 0);
    let pid = fork();
    assert!(pid >= 0);
    if pid == 0 {
        for _ in 0..40 {
            assert_eq!(mutex_lock(mutex), 0);
            assert_eq!(get(fd), 0, "woken waiter entered occupied mutex");
            put(fd, 1);
            yield_now();
            assert_eq!(get(fd), 1);
            put(fd, 0);
            assert_eq!(mutex_unlock(mutex), 0);
        }
        return 0;
    }
    // 只等待实际 block 计数变化；此时只有新子进程可能阻塞。
    loop {
        let mut now = [0; 8];
        assert_eq!(scheduler_stats(&mut now), 0);
        if now[2] > before[2] {
            break;
        }
        yield_now();
    }
    assert_eq!(mutex_unlock(mutex), 0);
    for _ in 0..40 {
        assert_eq!(mutex_lock(mutex), 0);
        assert_eq!(get(fd), 0);
        put(fd, 2);
        yield_now();
        assert_eq!(get(fd), 2, "mutex exclusivity broken");
        put(fd, 0);
        assert_eq!(mutex_unlock(mutex), 0);
    }
    let mut code = -1;
    assert_eq!(waitpid(pid, &mut code), pid);
    assert_eq!(code, 0);
    assert_eq!(close(fd), 0);
    println!("[bargcheck] PASS: wakeup rechecks the lock after barging");
    0
}
