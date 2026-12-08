#![no_std]
#![no_main]
#[macro_use]
extern crate user_lib;
use user_lib::{exec, fork, waitpid};
#[no_mangle]
pub fn main() -> i32 {
    assert_eq!(user_lib::getpid(), 0);
    let apps = [
        "00hello_world",
        "01yield_a",
        "02yield_b",
        "03yield_c",
        "04spin_x",
        "05spin_y",
        "06timer",
        "07bad_syscall_arg",
        "08bad_instruction",
        "09bad_address",
        "10bad_kernel_write",
        "11forktest",
    ];
    for name in apps {
        let pid = fork();
        assert!(pid >= 0);
        if pid == 0 {
            assert_eq!(exec(name), 0);
            panic!("exec returned");
        }
        let mut code = 0;
        assert_eq!(waitpid(pid, &mut code), pid);
        let expected = if matches!(
            name,
            "08bad_instruction" | "09bad_address" | "10bad_kernel_write"
        ) {
            -1
        } else {
            0
        };
        assert_eq!(code, expected);
    }
    let mut code = 0;
    let mut orphan = false;
    loop {
        let pid = waitpid(-1, &mut code);
        if pid == -1 {
            break;
        }
        assert!(pid > 0);
        assert_eq!(code, 77);
        orphan = true;
    }
    assert!(orphan);
    println!("orphan reaped PASS");
    0
}
