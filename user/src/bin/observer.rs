//! 固定执行 1024 次 getpid；30 ms 的期限不随 TRACE 改变。
//! 工作量与判定始终相同，串口观测开销可能使它错过期限。
#![no_std]
#![no_main]
#[macro_use]
extern crate user_lib;

use user_lib::{get_time_ms, getpid};

#[no_mangle]
pub fn main() -> i32 {
    const CALLS: usize = 1024;
    const DEADLINE_MS: usize = 30;
    let pid = getpid();
    let start = get_time_ms();
    for _ in 0..CALLS {
        assert_eq!(getpid(), pid);
    }
    let elapsed = get_time_ms() - start;
    println!(
        "[observer] calls={} elapsed_ms={} deadline_ms={} missed={}",
        CALLS,
        elapsed,
        DEADLINE_MS,
        usize::from(elapsed > DEADLINE_MS)
    );
    0
}
