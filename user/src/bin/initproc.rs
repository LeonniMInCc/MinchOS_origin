//! Launch shell, then reap it and any adopted orphans before shutdown.
#![no_std]
#![no_main]
#[macro_use]
extern crate user_lib;
use user_lib::{exec, fork, waitpid};
#[no_mangle]
pub fn main() -> i32 {
    match fork() {
        0 => {
            exec("user_shell");
            return 127;
        }
        -1 => return -1,
        _ => {}
    }
    let mut code = 0;
    loop {
        let pid = waitpid(-1, &mut code);
        if pid < 0 {
            break;
        }
        println!("[initproc] 回收子进程 {}，退出码 {}", pid, code);
    }
    0
}
