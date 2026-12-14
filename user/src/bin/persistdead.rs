//! Single-exec persistence probe: no intervening ELF reads can evict dirty data.
#![no_std]
#![no_main]
extern crate user_lib;
use user_lib::*;
#[no_mangle]
pub fn main() -> i32 {
    let mut payload = [b'X'; 64];
    payload[..16].copy_from_slice(b"CH16-PERSIST-v1:");
    payload[63] = b'\n';
    let fd = open("readme.txt", RDWR | CREATE | TRUNC);
    assert!(fd >= 0, "PERSIST_BAD open");
    assert_eq!(write(fd as usize, &payload), 64, "PERSIST_BAD write");
    assert_eq!(lseek(fd as usize, 0, 0), 0, "PERSIST_BAD seek");
    let mut readback = [0; 64];
    assert_eq!(read(fd as usize, &mut readback), 64, "PERSIST_BAD length");
    assert_eq!(readback, payload, "PERSIST_BAD bytes");
    assert_eq!(read(fd as usize, &mut readback), 0, "PERSIST_BAD EOF");
    assert_eq!(close(fd as usize), 0);
    println!("PERSIST_SAME bytes=64 eof=0 verified=64");
    let lock = user_lib::sync::mutex_create();
    assert!(lock >= 0);
    assert_eq!(user_lib::sync::mutex_lock(lock as usize), 0);
    user_lib::sync::mutex_lock(lock as usize);
    panic!("PERSIST_BAD deadlock returned");
}
