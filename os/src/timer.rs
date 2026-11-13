//! QEMU virt timebase = 10 MHz; timer interrupts only preempt U mode.
use crate::csr::{sie, sstatus, sstatus_bits};
pub const CLOCK_FREQ: usize = 10_000_000;
pub const TICKS_PER_SEC: usize = 100;
const STIE: usize = 1 << 5;

pub fn get_time() -> usize {
    let ticks;
    unsafe {
        core::arch::asm!("rdtime {}", out(reg) ticks, options(nomem, nostack));
    }
    ticks
}
pub fn set_next_trigger() {
    crate::sbi::set_timer(get_time() + CLOCK_FREQ / TICKS_PER_SEC);
}
pub fn init() {
    // 不可抢占内核：启用单个中断源，不启用 S 态全局中断。
    unsafe {
        sstatus::write(sstatus::read() & !sstatus_bits::SIE);
        sie::write(sie::read() | STIE);
    }
    set_next_trigger();
    assert_ne!(sie::read() & STIE, 0);
    assert_eq!(sstatus::read() & sstatus_bits::SIE, 0);
    info!("时钟中断已开启：{} Hz，内核自身不可抢占", TICKS_PER_SEC);
    info!(
        "timer: hz={} slice_ticks={} STIE={} SIE={}",
        TICKS_PER_SEC,
        CLOCK_FREQ / TICKS_PER_SEC,
        (sie::read() & STIE) >> 5,
        (sstatus::read() & sstatus_bits::SIE) >> 1
    );
}
