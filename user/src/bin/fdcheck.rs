//! Guest-side syscall contracts, real invalid pointers and page crossings.
#![no_std]
#![no_main]
#[macro_use]
extern crate user_lib;
use user_lib::syscall::sys_read_raw;
use user_lib::{fork, read, sys_write, sys_write_raw, waitpid};
#[repr(align(4096))]
struct Pages([u8; 8192]);
static mut PAGES: Pages = Pages([0; 8192]);
#[no_mangle]
pub fn main() -> i32 {
    use user_lib::syscall::{sys_close, sys_dup};
    assert_eq!(sys_dup(99), -1);
    assert_eq!(sys_close(99), -1);
    assert_eq!(sys_dup(1), 3);
    assert_eq!(sys_write(3, b"dup output\n"), 11);
    assert_eq!(sys_close(3), 0);
    assert_eq!(sys_close(3), -1);
    assert_eq!(sys_write(3, b"bad"), -1);
    println!("FD VALIDATION READY");
    let start = user_lib::get_time_ms();
    while user_lib::get_time_ms() - start < 300 {
        user_lib::yield_now();
    }
    // Harness queues K now; every rejected read below must leave it untouched.
    let mut b = [0u8; 2];
    let ptr = b.as_mut_ptr() as usize;
    for fd in [1, 2, 3, usize::MAX] {
        assert_eq!(sys_read_raw(fd, ptr, 1), -1);
    }
    assert_eq!(sys_write(0, b"bad"), -1);
    assert_eq!(sys_write(usize::MAX, b"bad"), -1);
    assert_eq!(sys_read_raw(0, usize::MAX, 0), 0);
    assert_eq!(sys_read_raw(0, usize::MAX - 1, 4), -1);
    for ptr in [0, 0x10000, 0x80200000, usize::MAX - 4095] {
        assert_eq!(sys_read_raw(0, ptr, 1), -1);
    }
    assert_eq!(sys_read_raw(0, 0x10000 + 4095, 2), -1);
    assert_eq!(sys_read_raw(0, 0x33000 - 1, 2), -1);
    assert_eq!(sys_write_raw(1, usize::MAX - 1, 4), -1);
    assert_eq!(sys_write_raw(1, usize::MAX - 4095, 1), -1);
    assert_eq!(sys_write(2, b"stderr works\n"), 13);
    let cross = unsafe { (&raw mut PAGES.0).cast::<u8>().add(4095) };
    unsafe {
        cross.write(b'P');
        cross.add(1).write(b'Q');
    }
    assert_eq!(sys_write_raw(1, cross as usize, 2), 2);
    let pid = fork();
    assert!(pid >= 0);
    if pid == 0 {
        println!("FD SIBLING scheduled while stdin empty");
        return 0;
    }
    println!("FD INPUT READY");
    // No PCB RefMut may remain alive while this read switches to our sibling.
    assert_eq!(read(0, &mut b[..1]), 1);
    assert_eq!(b[0], b'K');
    assert_eq!(sys_read_raw(0, cross as usize, 2), 1);
    assert_eq!(unsafe { cross.read() }, 0); // NUL is not SBI's -1.
    let mut code = 0;
    assert_eq!(waitpid(pid, &mut code), pid);
    assert_eq!(code, 0);
    println!("FD CHECK PASS");
    0
}
