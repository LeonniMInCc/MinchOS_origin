#![no_std]
#![no_main]
extern crate user_lib;
use user_lib::*;
#[no_mangle]
pub fn main() -> i32 {
    let fd = open("readme.txt", RDONLY);
    if fd < 0 {
        println!("cat: 打不开 readme.txt");
        return 1;
    }
    let mut total = 0;
    let mut b = [0; 256];
    loop {
        let n = read(fd as usize, &mut b);
        if n < 0 {
            return 1;
        }
        if n == 0 {
            break;
        }
        write(STDOUT, &b[..n as usize]);
        total += n;
    }
    close(fd as usize);
    println!("cat: 共 {} 字节", total);
    0
}
