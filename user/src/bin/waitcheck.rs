#![no_std]
#![no_main]

#[macro_use]
extern crate user_lib;
use user_lib::{fork, sys_waitpid, yield_now};

#[no_mangle]
pub fn main() -> i32 {
    let pid = fork();
    assert!(pid >= 0);
    if pid == 0 {
        for _ in 0..32 {
            yield_now();
        }
        return 37;
    }
    let mut status = -1;
    let got = sys_waitpid(pid, &mut status);
    println!(
        "[waitcheck] raw waitpid={} expected={} status={}",
        got, pid, status
    );
    assert_eq!(got, pid, "waitpid must block instead of returning -2");
    assert_eq!(status, 37);
    assert_eq!(sys_waitpid(pid, &mut status), -1);
    println!("[waitcheck] PASS: one syscall blocked, reaped once, status=37");
    0
}
