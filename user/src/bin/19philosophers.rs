#![no_std]
#![no_main]
#[macro_use]
extern crate user_lib;
use user_lib::sync::{mutex_create, mutex_lock, mutex_unlock, scheduler_stats};
use user_lib::{fork, get_time_ms, waitpid, yield_now};

#[no_mangle]
pub fn main() -> i32 {
    let mut forks = [0; 5];
    for id in &mut forks {
        let n = mutex_create();
        assert!(n >= 0);
        *id = n as usize;
    }
    let mut before = [0; 8];
    assert_eq!(scheduler_stats(&mut before), 0);
    let mut children = [0; 5];
    for (i, slot) in children.iter_mut().enumerate() {
        let pid = fork();
        assert!(pid >= 0);
        if pid == 0 {
            let j = (i + 1) % 5;
            let (first, second) = (i.min(j), i.max(j));
            for round in 0..3 {
                assert_eq!(mutex_lock(forks[first]), 0);
                yield_now();
                assert_eq!(mutex_lock(forks[second]), 0);
                println!(
                    "哲学家 {} 第 {} 轮：拿到叉子 {} 和 {}，开吃",
                    i, round, first, second
                );
                let deadline = get_time_ms() + 4;
                while get_time_ms() < deadline {
                    core::hint::spin_loop();
                }
                assert_eq!(mutex_unlock(forks[second]), 0);
                assert_eq!(mutex_unlock(forks[first]), 0);
                yield_now();
            }
            return 0;
        }
        *slot = pid;
    }
    for pid in children {
        let mut code = -1;
        assert_eq!(waitpid(pid, &mut code), pid);
        assert_eq!(code, 0);
    }
    let mut after = [0; 8];
    assert_eq!(scheduler_stats(&mut after), 0);
    println!(
        "[philosophers] yield={} preempt={} block={} wake={}",
        after[0] - before[0],
        after[1] - before[1],
        after[2] - before[2],
        after[3] - before[3]
    );
    println!("5 位哲学家都吃完了，没有人饿死。");
    0
}
