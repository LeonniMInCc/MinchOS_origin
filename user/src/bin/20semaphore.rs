#![no_std]
#![no_main]
#[macro_use]
extern crate user_lib;
use user_lib::sync::{semaphore_create, semaphore_down, semaphore_up};
use user_lib::{close, fork, lseek, open, read, waitpid, write, CREATE, RDWR, TRUNC};
#[no_mangle]
pub fn main() -> i32 {
    assert_eq!(semaphore_create(usize::MAX), -1);
    assert_eq!(semaphore_down(usize::MAX), -1);
    assert_eq!(semaphore_up(usize::MAX), -1);
    let mut sem = [0; 5];
    for (i, id) in sem.iter_mut().enumerate() {
        let result = semaphore_create(usize::from(i == 0));
        assert!(result >= 0, "semaphore_create failed");
        *id = result as usize;
    }
    let fd = open("sem-order", CREATE | RDWR | TRUNC);
    assert!(fd >= 0);
    let fd = fd as usize;
    let mut children = [0; 5];
    for i in (0..5).rev() {
        let pid = fork();
        assert!(pid >= 0);
        if pid == 0 {
            assert_eq!(semaphore_down(sem[i]), 0);
            assert_eq!(write(fd, &[b'0' + i as u8]), 1);
            println!("  信号量阶段 {} 完成", i);
            if i < 4 {
                assert_eq!(semaphore_up(sem[i + 1]), 0);
            }
            return 0;
        }
        children[i] = pid;
    }
    for pid in children {
        let mut code = -1;
        assert_eq!(waitpid(pid, &mut code), pid);
        assert_eq!(code, 0);
    }
    assert_eq!(lseek(fd, 0, 0), 0);
    let mut bytes = [0; 5];
    assert_eq!(read(fd, &mut bytes), 5);
    assert_eq!(&bytes, b"01234");
    assert_eq!(close(fd), 0);
    println!("5 个进程顺序执行完毕。[semaphore] PASS: exact order 01234");
    0
}
