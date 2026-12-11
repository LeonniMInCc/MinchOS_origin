#![no_std]
#![no_main]
#[macro_use]
extern crate user_lib;
use user_lib::{getchar, sync::scheduler_stats};
#[no_mangle]
pub fn main() -> i32 {
    let mut before = [0; 8];
    assert_eq!(scheduler_stats(&mut before), 0);
    println!("[uartcheck] READY for 200 bytes");
    for i in 0..200 {
        assert_eq!(getchar(), b'A' + (i % 26) as u8);
    }
    let mut after = [0; 8];
    assert_eq!(scheduler_stats(&mut after), 0);
    assert!(
        after[2] > before[2] && after[3] > before[3],
        "read must block and wake"
    );
    assert!(
        after[4] > before[4],
        "idle must wait instead of busy polling"
    );
    assert!(after[5] > before[5] && after[6] >= before[6] + 200);
    assert_eq!(after[7], 0);
    println!("[uartcheck] PASS: 200 exact bytes, blocked reader, WFI, IRQ, dropped=0");
    0
}
