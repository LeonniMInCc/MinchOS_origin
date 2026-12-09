#![no_std]
#![no_main]
#[macro_use]
extern crate user_lib;
#[no_mangle]
pub fn main() -> i32 {
    let mut b = [0; 4096];
    let n = user_lib::listdir(&mut b);
    if n < 0 {
        return 1;
    }
    let s = core::str::from_utf8(&b[..n as usize]).unwrap();
    for name in s.lines() {
        println!("  {}", name);
    }
    println!("共 {} 个文件", s.lines().count());
    0
}
