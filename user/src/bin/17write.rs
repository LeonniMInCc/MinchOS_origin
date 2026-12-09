#![no_std]
#![no_main]
extern crate user_lib;
use user_lib::*;
#[no_mangle]
pub fn main() -> i32 {
    let fd = open("readme.txt", WRONLY | CREATE | TRUNC);
    if fd < 0 {
        println!("write: 打不开 readme.txt");
        return 1;
    }
    let time = get_time_ms();
    let mut b = [0; 96];
    let prefix = b"CCNUOS file system works.\nwritten at ";
    b[..prefix.len()].copy_from_slice(prefix);
    let mut pos = prefix.len();
    let mut digits = [0; 20];
    let mut n = time;
    let mut count = 0;
    loop {
        digits[count] = b'0' + (n % 10) as u8;
        count += 1;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    for i in (0..count).rev() {
        b[pos] = digits[i];
        pos += 1;
    }
    b[pos] = b'\n';
    pos += 1;
    assert_eq!(write(fd as usize, &b[..pos]), pos as isize);
    close(fd as usize);
    println!(
        "write: 往 readme.txt 写了 {} 字节（时间戳 {} ms）",
        pos, time
    );
    0
}
