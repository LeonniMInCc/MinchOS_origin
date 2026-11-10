#![no_std]
#![no_main]
#[macro_use]
extern crate user_lib;
#[no_mangle]
pub fn main() -> i32 {
    println!("[霸占者] 连算 30000 次乘法，中途不 yield。");
    let mut power = 1u64;
    for i in 1..=30_000 {
        power = core::hint::black_box(power) * 3 % 998_244_353;
        if i % 10_000 == 0 {
            println!("[霸占者] 3^{} mod 998244353 = {}", i, power);
        }
    }
    println!("[霸占者] 算完了，现在才轮到别人。");
    0
}
