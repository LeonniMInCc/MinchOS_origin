#![no_std]
#![no_main]
#[macro_use]
extern crate user_lib;
use user_lib::sync::*;
use user_lib::{close, fork, lseek, open, read, waitpid, write, yield_now, CREATE, RDWR, TRUNC};

fn get(fd: usize, offset: isize) -> u8 {
    assert_eq!(lseek(fd, offset, 0), offset);
    let mut b = [0];
    assert_eq!(read(fd, &mut b), 1);
    b[0]
}
fn put(fd: usize, offset: isize, value: u8) {
    assert_eq!(lseek(fd, offset, 0), offset);
    assert_eq!(write(fd, &[value]), 1);
}
#[no_mangle]
pub fn main() -> i32 {
    let mutex = mutex_create();
    let cv = condvar_create();
    let ready = condvar_create();
    assert!(mutex >= 0 && cv >= 0 && ready >= 0);
    let (mutex, cv, ready) = (mutex as usize, cv as usize, ready as usize);
    assert_eq!(condvar_wait(usize::MAX, mutex), -1);
    assert_eq!(condvar_wait(cv, usize::MAX), -1);
    assert_eq!(condvar_wait(cv, mutex), -1, "wait requires a locked mutex");
    assert_eq!(condvar_signal(usize::MAX), -1);
    assert_eq!(condvar_broadcast(usize::MAX), -1);
    assert_eq!(
        condvar_broadcast(cv),
        0,
        "early notification has no waiters"
    );
    let fd = open("cv-state", CREATE | RDWR | TRUNC);
    assert!(fd >= 0);
    let fd = fd as usize;
    assert_eq!(write(fd, &[0, 0, 0]), 3); // ready / predicate / completed
    let mut children = [0; 5];
    for slot in children.iter_mut() {
        let pid = fork();
        assert!(pid >= 0);
        if pid == 0 {
            assert_eq!(mutex_lock(mutex), 0);
            put(fd, 0, get(fd, 0) + 1);
            assert_eq!(condvar_signal(ready), 0);
            while get(fd, 1) == 0 {
                assert_eq!(condvar_wait(cv, mutex), 0);
            }
            let done = get(fd, 2);
            yield_now(); // wait 返回时必须已重新持锁
            put(fd, 2, done + 1);
            assert_eq!(mutex_unlock(mutex), 0);
            return 0;
        }
        *slot = pid;
    }
    assert_eq!(mutex_lock(mutex), 0);
    while get(fd, 0) < 5 {
        assert_eq!(condvar_wait(ready, mutex), 0);
    }
    put(fd, 1, 1); // 先改受锁保护的共享条件，再广播
    assert_eq!(condvar_broadcast(cv), 5);
    assert_eq!(mutex_unlock(mutex), 0);
    for pid in children {
        let mut code = -1;
        assert_eq!(waitpid(pid, &mut code), pid);
        assert_eq!(code, 0);
    }
    assert_eq!(get(fd, 2), 5);
    assert_eq!(close(fd), 0);
    println!("5 个工人全部完成。[condvar] PASS: predicate + handshake, lock reacquired");
    0
}
