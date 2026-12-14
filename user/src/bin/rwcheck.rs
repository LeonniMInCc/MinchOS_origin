#![no_std]
#![no_main]
#[macro_use]
extern crate user_lib;
use user_lib::sync::*;
use user_lib::{close, fork, lseek, open, read, waitpid, write, yield_now, CREATE, RDWR, TRUNC};
#[no_mangle]
pub fn main() -> i32 {
    let lock = rwlock_create();
    assert!(lock >= 0);
    let lock = lock as usize;
    assert_eq!(rwlock_read(usize::MAX), -1);
    assert_eq!(rwlock_write(usize::MAX), -1);
    assert_eq!(rwlock_read_unlock(lock), -1);
    assert_eq!(rwlock_write_unlock(lock), -1);
    let ready = semaphore_create(0) as usize;
    let release = semaphore_create(0) as usize;
    let intent = semaphore_create(0) as usize;
    let fd = open("rw-order", CREATE | RDWR | TRUNC);
    assert!(fd >= 0);
    let fd = fd as usize;
    let mut children = [0; 4];
    for slot in children.iter_mut().take(2) {
        let pid = fork();
        assert!(pid >= 0);
        if pid == 0 {
            assert_eq!(rwlock_read(lock), 0);
            assert_eq!(semaphore_up(ready), 0);
            assert_eq!(semaphore_down(release), 0);
            assert_eq!(rwlock_read_unlock(lock), 0);
            return 0;
        }
        *slot = pid;
    }
    // 两名读者都持锁才能通过此屏障，错误的独占读锁会死锁。
    assert_eq!(semaphore_down(ready), 0);
    assert_eq!(semaphore_down(ready), 0);
    let writer = fork();
    assert!(writer >= 0);
    if writer == 0 {
        assert_eq!(semaphore_up(intent), 0);
        assert_eq!(rwlock_write(lock), 0);
        assert_eq!(write(fd, b"W"), 1);
        yield_now();
        assert_eq!(rwlock_write_unlock(lock), 0);
        return 0;
    }
    children[2] = writer;
    assert_eq!(semaphore_down(intent), 0);
    // 用真实的写等待队列状态握手，不猜测 yield 次数。
    while rwlock_waiting_writers(lock) != 1 {
        yield_now();
    }
    let late = fork();
    assert!(late >= 0);
    if late == 0 {
        assert_eq!(rwlock_read(lock), 0);
        assert_eq!(write(fd, b"R"), 1);
        assert_eq!(rwlock_read_unlock(lock), 0);
        return 0;
    }
    children[3] = late;
    assert_eq!(semaphore_up(release), 0);
    assert_eq!(semaphore_up(release), 0);
    for pid in children {
        let mut code = -1;
        assert_eq!(waitpid(pid, &mut code), pid);
        assert_eq!(code, 0);
    }
    assert_eq!(lseek(fd, 0, 0), 0);
    let mut order = [0; 2];
    assert_eq!(read(fd, &mut order), 2);
    assert_eq!(&order, b"WR", "late reader bypassed waiting writer");
    assert_eq!(close(fd), 0);
    println!("[rwcheck] PASS: concurrent readers, exclusive writer, late reader waits");
    0
}
