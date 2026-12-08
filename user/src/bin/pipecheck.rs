//! Runtime assertions of the actual ABI, never mocked descriptors.
#![no_std]
#![no_main]
#[macro_use]
extern crate user_lib;
use user_lib::syscall::{sys_pipe_raw, sys_read_raw};
use user_lib::{close, dup, dup2, fork, pipe, read, waitpid, write};
#[repr(C, align(4096))]
struct Pages([u8; 8192]);
static mut PAGES: Pages = Pages([0; 8192]);
#[no_mangle]
pub fn main() -> i32 {
    let mut f = [-1; 2];
    for address in [
        0,
        usize::MAX,
        usize::MAX - 3,
        0x80200000,
        main as *const () as usize,
    ] {
        assert_eq!(sys_pipe_raw(address), -1);
    }
    let base = (&raw mut PAGES) as usize;
    assert_eq!(sys_pipe_raw(base + 4093), 0); // unaligned across two writable pages
    let a = unsafe { core::ptr::read_unaligned((base + 4093) as *const i32) } as usize;
    let b = unsafe { core::ptr::read_unaligned((base + 4097) as *const i32) } as usize;
    assert_eq!((a, b), (3, 4));
    close(a);
    close(b);
    // Last writable bytes followed by an unmapped guard; no partial user store.
    unsafe {
        core::ptr::write_bytes((base + 8190) as *mut u8, 0x5a, 2);
    }
    assert_eq!(sys_pipe_raw(base + 8190), -1);
    assert_eq!(unsafe { core::ptr::read((base + 8190) as *const u8) }, 0x5a);
    assert_eq!(pipe(&mut f), 0);
    assert_eq!(f, [3, 4]);
    let (r, w) = (f[0] as usize, f[1] as usize);
    assert_eq!(read(w, &mut [0]), -1);
    assert_eq!(write(r, b"x"), -1);
    assert_eq!(dup(999), -1);
    assert_eq!(dup2(999, 999), -1);
    assert_eq!(dup2(r, r), r as isize);
    assert_eq!(dup2(999, r), -1);
    assert_eq!(dup2(r, 64), -1);
    let copy = dup(w);
    assert_eq!(copy, 5);
    assert_eq!(dup2(w, 6), 6);
    assert_eq!(close(w), 0);
    assert_eq!(write(copy as usize, b"\0\xffX"), 3);
    assert_eq!(close(copy as usize), 0);
    let mut out = [0; 3];
    assert_eq!(read(r, &mut out), 3);
    assert_eq!(out, [0, 255, b'X']);
    // Invalid destination cannot consume queued bytes.
    assert_eq!(write(6, b"Z"), 1);
    assert_eq!(sys_read_raw(r, main as *const () as usize, 1), -1);
    assert_eq!(read(r, &mut out), 1);
    assert_eq!(out[0], b'Z');
    close(6);
    assert_eq!(read(r, &mut out), 0);
    close(r);
    assert_eq!(close(r), -1);
    // Only one free slot: allocating the second end must roll the first back.
    let mut held = [0usize; 61];
    for (i, fd) in held.iter_mut().enumerate() {
        *fd = dup(1) as usize;
        assert_eq!(*fd, i + 3);
    }
    close(held[60]);
    f = [-77, -88];
    assert_eq!(pipe(&mut f), -1);
    assert_eq!(f, [-77, -88]);
    assert_eq!(dup(1), 63);
    for fd in held {
        close(fd);
    }
    assert_eq!(pipe(&mut f), 0);
    assert_eq!(f, [3, 4]);
    close(3);
    assert_eq!(write(4, b"broken"), -1);
    close(4);
    // dup2 replacement closes an unrelated writer, making its reader see EOF.
    let mut other = [0; 2];
    assert_eq!(pipe(&mut f), 0);
    assert_eq!(pipe(&mut other), 0);
    assert_eq!(dup2(f[1] as usize, other[1] as usize), other[1] as isize);
    assert_eq!(read(other[0] as usize, &mut out), 0);
    for fd in [f[0], f[1], other[0], other[1]] {
        close(fd as usize);
    }
    assert_eq!(pipe(&mut f), 0);
    let child = fork();
    assert!(child >= 0);
    if child == 0 {
        close(f[0] as usize);
        user_lib::write_or_exit(f[1] as usize, b"signal");
        return 99;
    }
    // Child inherited a read end; parent closing alone does not break the pipe.
    close(f[0] as usize);
    close(f[1] as usize);
    let mut code = 0;
    assert_eq!(waitpid(child, &mut code), child);
    assert_eq!(code, 141);
    // Reader disappears after progress while writer is suspended on a full ring.
    assert_eq!(pipe(&mut f), 0);
    let child = fork();
    assert!(child >= 0);
    if child == 0 {
        close(f[1] as usize);
        assert_eq!(read(f[0] as usize, &mut [0]), 1);
        close(f[0] as usize);
        return 0;
    }
    close(f[0] as usize);
    let partial = write(f[1] as usize, &[0xa5; 4096]);
    assert!(partial > 0 && partial < 4096);
    close(f[1] as usize);
    assert_eq!(waitpid(child, &mut code), child);
    assert_eq!(code, 0);
    println!("PIPE broken-reader partial={}", partial);
    println!("PIPE CHECK PASS: pointers rollback dup2 EOF binary broken reader cooperative exit");
    0
}
