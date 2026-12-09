#![no_std]
#![no_main]
#[macro_use]
extern crate user_lib;
use user_lib::sync::*;
use user_lib::{fork, wait};
#[no_mangle]
pub fn main() -> i32 {
    let mut forks = [0; 5];
    for id in &mut forks {
        let n = mutex_create();
        assert!(n >= 0);
        *id = n as usize;
    }
    let ready = semaphore_create(0) as usize;
    let gate = semaphore_create(0) as usize;
    for i in 0..5 {
        let pid = fork();
        assert!(pid >= 0);
        if pid == 0 {
            assert_eq!(mutex_lock(forks[i]), 0);
            println!("哲学家 {} 拿到了左叉 {}", i, i);
            assert_eq!(semaphore_up(ready), 0);
            assert_eq!(semaphore_down(gate), 0);
            assert_eq!(mutex_lock(forks[(i + 1) % 5]), 0);
            println!("居然吃上了：错误，确定性屏障失效");
            return -1;
        }
    }
    // 只有五人都持有左叉，才同时放行去拿右叉，不依赖调度运气。
    for _ in 0..5 {
        assert_eq!(semaphore_down(ready), 0);
    }
    for _ in 0..5 {
        assert_eq!(semaphore_up(gate), 0);
    }
    wait(&mut 0);
    panic!("deadlock returned");
}
