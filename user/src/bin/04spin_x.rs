#![no_std]
#![no_main]
#[macro_use]
extern crate user_lib;
use user_lib::get_time;

#[no_mangle]
pub fn main() -> i32 {
    println!("[X] 开始，不调用 yield");
    let total = get_time();
    for part in 0..6 {
        let start = get_time();
        let mut value = 1usize;
        // 固定工作量；black_box 防止优化掉。不能以时间忙等替代固定计算。
        for _ in 0..8_000_000 {
            value = core::hint::black_box(value.wrapping_mul(3).wrapping_add(1));
        }
        // x_n = (3^(n+1)-1)/2 mod 2^64, n=8_000_000.
        assert_eq!(
            value, 0xa068_fb8c_e5ad_bc01,
            "preemption corrupted computation"
        );
        println!("[X] checksum OK");
        println!("[X] 第 {} 段算完，墙钟 {} ms", part, get_time() - start);
    }
    println!("[X] 全部算完，总墙钟 {} ms", get_time() - total);
    0
}
