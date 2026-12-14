#![no_std]
#![no_main]
extern crate user_lib;
use user_lib::*;
#[repr(C, align(4096))]
struct Pages([u8; 8192]);
static mut PAGES: Pages = Pages([0; 8192]);
fn raw(id: usize, a: usize, b: usize, c: usize) -> isize {
    let out: isize;
    // SAFETY: ecall uses the kernel a0/a1/a2/a7 ABI; a0 is output and the trap path preserves other user registers.
    // Deliberately invalid integer arguments are validated by the kernel, not dereferenced by Rust here.
    unsafe {
        core::arch::asm!("ecall", inlateout("a0") a => out, in("a1") b, in("a2") c, in("a7") id);
    }
    out
}
#[no_mangle]
pub fn main() -> i32 {
    let fd = open("offset.txt", RDWR | CREATE | TRUNC);
    assert!(fd >= 0);
    let fd = fd as usize;
    assert_eq!(write(fd, b"abcdef"), 6);
    let path = b"offset.txt\0";
    assert_eq!(raw(56, path.as_ptr() as usize | (1usize << 39), 0, 0), -1);
    assert_eq!(raw(1024, path.as_ptr() as usize, 4096, 0), -1);
    assert_eq!(raw(63, fd, path.as_ptr() as usize, 1), -1);
    assert_eq!(raw(56, usize::MAX, 0, 0), -1);
    assert_eq!(raw(1024, usize::MAX, 4096, 0), -1);
    assert_eq!(lseek(fd, 0, 0), 0);
    let dupfd = dup(fd) as usize;
    let independent = open("offset.txt", RDONLY) as usize;
    let mut b = [0; 2];
    assert_eq!(read(fd, &mut b), 2);
    assert_eq!(&b, b"ab");
    assert_eq!(read(dupfd, &mut b), 2);
    assert_eq!(&b, b"cd");
    assert_eq!(read(independent, &mut b), 2);
    assert_eq!(&b, b"ab");
    let pid = fork();
    if pid == 0 {
        let mut b = [0; 2];
        assert_eq!(read(fd, &mut b), 2);
        assert_eq!(&b, b"ef");
        sys_exit(0)
    }
    let mut ec = 99;
    assert_eq!(waitpid(pid, &mut ec), pid);
    assert_eq!(ec, 0);
    assert_eq!(read(fd, &mut b), 0);
    assert_eq!(open("offset.txt", RDONLY | TRUNC), -1);
    assert_eq!(open("offset.txt", 3), -1);
    assert_eq!(open("offset.txt", 0x80000000), -1);
    assert_eq!(lseek(fd, -7, 1), -1);
    assert_eq!(lseek(fd, 79360, 0), 79360);
    assert_eq!(write(fd, b"x"), -1);
    assert_eq!(lseek(fd, 14000, 0), 14000);
    assert_eq!(write(fd, b"tail"), 4);
    assert_eq!(lseek(fd, 13998, 0), 13998);
    let mut hole = [1; 6];
    assert_eq!(read(fd, &mut hole), 6);
    assert_eq!(&hole, b"\0\0tail");
    // SAFETY: PAGES is an initialized aligned 8192-byte static in this single-threaded process; this is its only mutable slice.
    // No other reference to PAGES exists while pages is used.
    let pages = unsafe {
        core::slice::from_raw_parts_mut(core::ptr::addr_of_mut!(PAGES.0).cast::<u8>(), 8192)
    };
    let n = listdir(&mut pages[4090..]);
    assert!(n > 6);
    assert!(core::str::from_utf8(&pages[4090..4090 + n as usize])
        .unwrap()
        .contains("offset.txt"));
    let mut tiny = [23; 2];
    assert_eq!(listdir(&mut tiny), -1);
    assert_eq!(tiny, [23; 2]);
    // Copy the actual disk ELF, then corrupt the second LOAD's permissions.
    let src = open("00hello_world", RDONLY) as usize;
    let dst = open("latebad", RDWR | CREATE | TRUNC) as usize;
    let mut chunk = [0; 512];
    loop {
        let n = read(src, &mut chunk);
        assert!(n >= 0);
        if n == 0 {
            break;
        }
        assert_eq!(write(dst, &chunk[..n as usize]), n);
    }
    close(src);
    assert_eq!(lseek(dst, 0, 0), 0);
    assert_eq!(read(dst, &mut chunk[..64]), 64);
    let phoff = u64::from_le_bytes(chunk[32..40].try_into().unwrap()) as usize;
    let phnum = u16::from_le_bytes(chunk[56..58].try_into().unwrap()) as usize;
    let mut load = 0;
    for n in 0..phnum {
        let pos = (phoff + n * 56) as isize;
        assert_eq!(lseek(dst, pos, 0), pos);
        assert_eq!(read(dst, &mut chunk[..56]), 56);
        if u32::from_le_bytes(chunk[..4].try_into().unwrap()) == 1 {
            load += 1;
            if load == 2 {
                assert_eq!(lseek(dst, pos + 4, 0), pos + 4);
                assert_eq!(write(dst, &2u32.to_le_bytes()), 4);
                break;
            }
        }
    }
    assert!(load >= 2);
    close(dst);
    assert_eq!(exec("latebad"), -1);
    println!("[fscheck] later LOAD rejection preserved running program");
    let bad = open("badelf", WRONLY | CREATE | TRUNC) as usize;
    assert_eq!(write(bad, b"not an ELF"), 10);
    close(bad);
    assert_eq!(exec("badelf"), -1);
    println!("[fscheck] corrupt exec preserved old program");
    assert_eq!(unlink("offset.txt"), 0);
    assert_eq!(open("offset.txt", RDONLY), -1);
    let newfd = open("offset.txt", RDWR | CREATE | TRUNC) as usize;
    assert_eq!(write(newfd, b"new"), 3);
    assert_eq!(lseek(fd, 0, 0), 0);
    assert_eq!(read(fd, &mut b), 2);
    assert_eq!(&b, b"ab");
    close(newfd);
    close(fd);
    close(dupfd);
    close(independent);
    println!("[fscheck] shared fork/dup offsets, independent open, flags, lseek holes/max, crosspage listdir PASS");
    0
}
