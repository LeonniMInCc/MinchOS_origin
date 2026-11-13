#![no_std]
#![no_main]
#[macro_use]
extern crate user_lib;
static mut COOKIE: usize = 0;
#[no_mangle]
pub fn main() -> i32 {
    let mut local = [111usize; 32];
    for round in 0..4 {
        unsafe {
            core::ptr::addr_of_mut!(COOKIE).write_volatile(111 + round);
        }
        local[round] += round;
        println!("[A] 第 {} 轮 —— 让出 CPU", round);
        assert_eq!(user_lib::yield_now(), 0);
        assert_eq!(
            unsafe { core::ptr::addr_of!(COOKIE).read_volatile() },
            111 + round
        );
        assert_eq!(core::hint::black_box(&local)[round], 111 + round);
    }
    println!("[A] 四轮跑完，隔离完好");
    0
}
