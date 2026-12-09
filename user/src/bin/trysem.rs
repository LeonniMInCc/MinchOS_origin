#![no_std]
#![no_main]
#[macro_use]
extern crate user_lib;
use user_lib::sync::*;
use user_lib::{fork, get_time_ms, waitpid, yield_now};
#[no_mangle]
pub fn main() -> i32 {
    let max = semaphore_create(isize::MAX as usize) as usize;
    assert_eq!(semaphore_up(max), -1, "overflow must be rejected");
    assert_eq!(semaphore_try_down(max), 0);
    assert_eq!(semaphore_up(max), 0);
    let empty = semaphore_create(0) as usize;
    assert_eq!(semaphore_try_down(empty), -1);
    assert_eq!(semaphore_try_down(usize::MAX), -1);
    assert_eq!(semaphore_up(empty), 0);
    assert_eq!(semaphore_try_down(empty), 0);
    let mut forks = [0; 5];
    for f in &mut forks {
        let n = semaphore_create(1);
        assert!(n >= 0);
        *f = n as usize;
    }
    let mut children = [0; 5];
    for (i, slot) in children.iter_mut().enumerate() {
        let pid = fork();
        assert!(pid >= 0);
        if pid == 0 {
            let deadline = get_time_ms() + 5000;
            let mut retries = 0;
            for _ in 0..3 {
                loop {
                    assert!(
                        get_time_ms() < deadline,
                        "try-down strategy made no progress"
                    );
                    assert_eq!(semaphore_down(forks[i]), 0);
                    yield_now();
                    if semaphore_try_down(forks[(i + 1) % 5]) == 0 {
                        break;
                    }
                    assert_eq!(semaphore_up(forks[i]), 0);
                    retries += 1;
                    for _ in 0..=i {
                        yield_now();
                    }
                }
                assert_eq!(semaphore_up(forks[(i + 1) % 5]), 0);
                assert_eq!(semaphore_up(forks[i]), 0);
            }
            println!("[trysem] worker={} meals=3 retries={}", i, retries);
            return 0;
        }
        *slot = pid;
    }
    for pid in children {
        let mut code = -1;
        assert_eq!(waitpid(pid, &mut code), pid);
        assert_eq!(code, 0);
    }
    println!("[trysem] PASS: 15 meals, nonblocking failure, overflow rejected");
    0
}
