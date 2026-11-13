#![no_std]
#![no_main]
#[macro_use]
extern crate user_lib;
use user_lib::{get_time, yield_now};
#[no_mangle]
pub fn main() -> i32 {
    let start = get_time();
    let mut yields = 0;
    while get_time() - start < 50 {
        yield_now();
        yields += 1;
    }
    println!(
        "[计时] 忙等 {} ms 期间，我主动让出了 {} 次 CPU。",
        get_time() - start,
        yields
    );
    0
}
