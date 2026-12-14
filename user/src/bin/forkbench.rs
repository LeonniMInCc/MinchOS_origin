//! Millisecond clock: amortize resolution over 32 fork/wait and 256 copy operations.
#![no_std]
#![no_main]
extern crate user_lib;
use user_lib::*;
const N: usize = 262144;
static mut DATA: [u8; N] = [0; N];
static mut COPY: [u8; N] = [0; N];
#[no_mangle]
pub fn main() -> i32 {
    // SAFETY: single-threaded process; fork gives the child independent physical pages.
    let data = unsafe { &mut *(&raw mut DATA) };
    // SAFETY: COPY is disjoint from DATA and only accessed by this thread.
    let copy = unsafe { &mut *(&raw mut COPY) };
    for (i, b) in data.iter_mut().enumerate() {
        *b = (i % 256) as u8;
    }
    for round in 0..5 {
        let start = get_time_ms();
        for _ in 0..32 {
            let pid = fork();
            assert!(pid >= 0, "FORKBENCH_BAD fork");
            if pid == 0 {
                assert_eq!(data[255], 255, "FORKBENCH_BAD child");
                return 0;
            }
            let mut code = -1;
            assert_eq!(waitpid(pid, &mut code), pid, "FORKBENCH_BAD wait");
            assert_eq!(code, 0, "FORKBENCH_BAD exit");
        }
        let elapsed = get_time_ms() - start;
        let start = get_time_ms();
        for _ in 0..256 {
            core::hint::black_box(&mut *copy).copy_from_slice(core::hint::black_box(&*data));
        }
        let copy_ms = get_time_ms() - start;
        let checksum: usize = copy[..256].iter().map(|x| *x as usize).sum();
        assert_eq!(checksum, 32640, "FORKBENCH_BAD copy");
        println!(
            "FORKBENCH round={} forks=32 elapsed_ms={} copy_ms={} bytes=262144 checksum={}",
            round, elapsed, copy_ms, checksum
        );
    }
    0
}
