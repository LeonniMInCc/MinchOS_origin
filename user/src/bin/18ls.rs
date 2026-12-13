//! List the built-in ELF images; ch10 does not have disk files yet.
#![no_std]
#![no_main]
#[macro_use]
extern crate user_lib;

include!(concat!(env!("OUT_DIR"), "/app_names.rs"));

#[no_mangle]
pub fn main() -> i32 {
    for name in APP_NAMES {
        println!("{}", name);
    }
    println!("共 {} 个文件（内嵌用户程序）", APP_NAMES.len());
    0
}
