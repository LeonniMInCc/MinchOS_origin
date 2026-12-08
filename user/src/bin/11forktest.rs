#![no_std]
#![no_main]
#[macro_use]
extern crate user_lib;
use user_lib::{
    exec, fork, getpid,
    syscall::{sys_exec_raw, sys_waitpid},
    waitpid, yield_now,
};
static mut MARK: usize = 0xf00d;
#[repr(align(4096))]
struct Pages([u8; 8192]);
static mut PAGES: Pages = Pages([0; 8192]);
#[no_mangle]
pub fn main() -> i32 {
    let me = getpid();
    let mark = &raw mut MARK;
    println!(
        "[fork] 我是 pid {}，MARK @ {:#x} = {:#x}",
        me,
        mark as usize,
        unsafe { mark.read_volatile() }
    );
    assert_eq!(exec("missing-program"), -1);
    for (p, n, a) in [
        (usize::MAX - 1, 8, 0),
        (0x80200000, 4, 0),
        (0, 0, 0),
        (mark as usize, 65, 0),
        (mark as usize, 1, 1),
    ] {
        assert_eq!(sys_exec_raw(p, n, a), -1);
    }
    assert_eq!(getpid(), me);
    assert_eq!(unsafe { mark.read_volatile() }, 0xf00d);
    println!("exec rejection PASS");
    let pid = fork();
    assert!(pid >= 0);
    if pid == 0 {
        unsafe {
            mark.write_volatile(0xbeef);
        }
        println!(
            "[fork] 子进程 pid={}，fork 返回 0，把 MARK @ {:#x} 改成 {:#x}",
            getpid(),
            mark as usize,
            unsafe { mark.read_volatile() }
        );
        for _ in 0..32 {
            yield_now();
        }
        return 42;
    }
    println!("[fork] 父进程 pid={}，fork 返回 {}", me, pid);
    let mut code: i32 = -99;
    let out = &mut code as *mut i32 as usize;
    assert_eq!(sys_waitpid(pid, out, 0), -2);
    assert_eq!(sys_waitpid(pid, out, 1), 0);
    assert_eq!(code, -99);
    println!("WNOHANG PASS");
    for ptr in [
        usize::MAX - 1,
        0,
        0x10000,
        0x80200000,
        0xffffffffffffe000,
        0x32ffe,
    ] {
        assert_eq!(sys_waitpid(pid, ptr, 0), -1);
    }
    assert_eq!(sys_waitpid(pid, out, 2), -1);
    assert_eq!(sys_waitpid(-2, out, 0), -1);
    // Deliberately unaligned across two writable pages: no direct *mut i32 access.
    let cross = unsafe { &raw mut PAGES.0 as *mut u8 as usize + 4094 };
    loop {
        let n = sys_waitpid(pid, cross, 1);
        if n == 0 {
            yield_now();
            continue;
        }
        assert_eq!(n, pid);
        break;
    }
    let mut bytes = [0u8; 4];
    for (i, b) in bytes.iter_mut().enumerate() {
        *b = unsafe { ((cross + i) as *const u8).read_volatile() };
    }
    assert_eq!(i32::from_ne_bytes(bytes), 42);
    assert_eq!(sys_waitpid(pid, out, 0), -1);
    assert_eq!(unsafe { mark.read_volatile() }, 0xf00d);
    println!(
        "[fork] 父进程的 MARK @ {:#x} 仍是 {:#x}",
        mark as usize,
        unsafe { mark.read_volatile() }
    );
    println!("[fork] 父进程回收了 pid {}，退出码 42", pid);
    println!("MARK isolation PASS");
    println!("wait validation PASS");
    let reused = fork();
    if reused == 0 {
        return 0;
    }
    assert_eq!(reused, pid);
    assert_eq!(waitpid(reused, &mut code), reused);
    assert_eq!(code, 0);
    println!("PID reuse PASS");
    let orphan_parent = fork();
    assert!(orphan_parent >= 0);
    if orphan_parent == 0 {
        let child = fork();
        assert!(child >= 0);
        if child == 0 {
            for _ in 0..64 {
                yield_now();
            }
            return 77;
        }
        return 0;
    }
    assert_eq!(waitpid(orphan_parent, &mut code), orphan_parent);
    assert_eq!(code, 0);
    0
}
