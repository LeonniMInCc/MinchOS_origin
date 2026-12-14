#![no_std]
#![no_main]
#[macro_use]
extern crate user_lib;
use user_lib::{fork, sys_waitpid, yield_now};
#[repr(align(4096))]
struct Pages([u8; 8192]);
static mut STATUS: Pages = Pages([0; 8192]);
#[no_mangle]
pub fn main() -> i32 {
    let pid = fork();
    assert!(pid >= 0);
    if pid == 0 {
        yield_now();
        return 73;
    }
    for ptr in [
        0x80200000usize,
        usize::MAX,
        1usize << 39,
        main as *const () as usize,
    ] {
        assert_eq!(sys_waitpid(pid, ptr as *mut i32), -1);
    }
    // 状态码跨两页且不对齐，必须逐字节复制，不能构造 &mut i32。
    // SAFETY: STATUS owns 8192 initialized bytes; offset 4094 and the following four bytes remain in that allocation.
    // This single-threaded process has no other references to STATUS.
    let ptr = unsafe { (&raw mut STATUS.0).cast::<u8>().add(4094) };
    assert_eq!(
        sys_waitpid(pid, ptr.cast()),
        pid,
        "bad pointer consumed the child"
    );
    let mut bytes = [0; 4];
    for (i, byte) in bytes.iter_mut().enumerate() {
        // SAFETY: i is 0..4, so ptr.add(i) stays within STATUS; waitpid has returned and no concurrent writer remains.
        *byte = unsafe { ptr.add(i).read_volatile() };
    }
    assert_eq!(i32::from_ne_bytes(bytes), 73);
    println!("[waitargs] PASS: invalid pointers preserve child, unaligned cross-page status=73");
    0
}
