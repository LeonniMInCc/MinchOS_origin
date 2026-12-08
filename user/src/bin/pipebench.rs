//! 1 MiB, checks every byte including NUL/invalid UTF-8; clock is milliseconds.
#![no_std]
#![no_main]
#[macro_use]
extern crate user_lib;
use user_lib::{close, fork, get_time_ms, pipe, read, waitpid, write};
const TOTAL: usize = 1024 * 1024;
fn byte(i: usize) -> u8 {
    (i.wrapping_mul(37) ^ (i >> 8)) as u8
}
#[no_mangle]
pub fn main() -> i32 {
    let mut f = [0; 2];
    assert_eq!(pipe(&mut f), 0);
    let start = get_time_ms();
    let pid = fork();
    assert!(pid >= 0);
    if pid == 0 {
        close(f[1] as usize);
        let mut buf = [0; 1024];
        let mut total = 0;
        let mut sum = 0u64;
        loop {
            let n = read(f[0] as usize, &mut buf);
            assert!(n >= 0);
            if n == 0 {
                break;
            }
            for &b in &buf[..n as usize] {
                assert_eq!(b, byte(total));
                sum += b as u64;
                total += 1;
            }
        }
        assert_eq!(total, TOTAL);
        close(f[0] as usize);
        println!("PIPE BENCH reader bytes={} checksum={}", total, sum);
        return 0;
    }
    close(f[0] as usize);
    let mut buf = [0; 1024];
    let mut sum = 0u64;
    for block in 0..TOTAL / buf.len() {
        for (i, b) in buf.iter_mut().enumerate() {
            *b = byte(block * 1024 + i);
            sum += *b as u64;
        }
        assert_eq!(write(f[1] as usize, &buf), buf.len() as isize);
    }
    close(f[1] as usize);
    let mut code = 0;
    assert_eq!(waitpid(pid, &mut code), pid);
    assert_eq!(code, 0);
    let elapsed = get_time_ms() - start;
    assert!(elapsed > 0);
    println!(
        "PIPE BENCH PASS bytes={} checksum={} elapsed_ms={} ns_per_byte={} KiB_per_s={}",
        TOTAL,
        sum,
        elapsed,
        elapsed * 1_000_000 / TOTAL,
        1024 * 1000 / elapsed
    );
    0
}
