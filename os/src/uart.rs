//! QEMU virt 的 NS16550 接收中断，PLIC hart 0 S-mode context 1。
//! SIE 始终为 0；用户态响应外中断，idle 主动 claim，WFI 等待挂起中断。
use crate::sync::{UPSafeCell, WaitQueue};
use core::arch::asm;

const UART: usize = 0x1000_0000;
const IRQ: u32 = 10;
const PRIORITY: usize = 0x0c00_0000 + IRQ as usize * 4;
const ENABLE: usize = 0x0c00_2080;
const THRESHOLD: usize = 0x0c20_1000;
const CLAIM: usize = THRESHOLD + 4;
const CAPACITY: usize = 256;

struct Ring {
    bytes: [u8; CAPACITY],
    head: usize,
    len: usize,
}
impl Ring {
    const fn new() -> Self {
        Self {
            bytes: [0; CAPACITY],
            head: 0,
            len: 0,
        }
    }
    fn push(&mut self, byte: u8) -> bool {
        if self.len == CAPACITY {
            return false;
        }
        self.bytes[(self.head + self.len) % CAPACITY] = byte;
        self.len += 1;
        true
    }
    fn pop(&mut self) -> Option<u8> {
        if self.len == 0 {
            return None;
        }
        let byte = self.bytes[self.head];
        self.head = (self.head + 1) % CAPACITY;
        self.len -= 1;
        Some(byte)
    }
}
// SAFETY: 单核不可抢占，ISR、idle 和读系统调用共用此规则。
static RX: UPSafeCell<Ring> = unsafe { UPSafeCell::new(Ring::new()) };
static READERS: WaitQueue = WaitQueue::new();
// SAFETY: IO_WAITING accesses run on one hart with SIE=0; each counter borrow ends before READERS.wait schedules.
static IO_WAITING: UPSafeCell<usize> = unsafe { UPSafeCell::new(0) };

fn fence() {
    // SAFETY: fence iorw orders MMIO; no memory operands, stack changes or undeclared register clobbers.
    unsafe {
        asm!("fence iorw, iorw", options(nostack));
    }
}
fn read8(offset: usize) -> u8 {
    fence();
    // SAFETY: Private callers use byte offsets 0..5 in the identity-mapped QEMU NS16550 MMIO page; volatile performs register access.
    let value = unsafe { ((UART + offset) as *const u8).read_volatile() };
    fence();
    value
}
fn write8(offset: usize, value: u8) {
    fence();
    // SAFETY: Private callers use byte offsets 1..4 in the mapped NS16550 MMIO page; DLAB is cleared before IER access.
    unsafe {
        ((UART + offset) as *mut u8).write_volatile(value);
    }
    fence();
}
fn read32(address: usize) -> u32 {
    fence();
    // SAFETY: Private callers supply aligned mapped PLIC register constants (CLAIM); volatile preserves the claim side effect.
    let value = unsafe { (address as *const u32).read_volatile() };
    fence();
    value
}
fn write32(address: usize, value: u32) {
    fence();
    // SAFETY: Private callers supply aligned mapped PLIC priority/enable/threshold/claim constants; volatile preserves completion.
    unsafe {
        (address as *mut u32).write_volatile(value);
    }
    fence();
}

pub fn init() {
    write8(3, read8(3) & !0x80); // DLAB=0，offset 1 指向 IER
    write8(1, 0);
    write8(2, 1); // FIFO enable，触发阈值 1；不清除已到达的字符
    write8(4, read8(4) | 8);
    write32(PRIORITY, 1);
    write32(ENABLE, 1 << IRQ);
    write32(THRESHOLD, 0);
    write8(1, 1); // 只开启接收数据中断，输出仍由 SBI 承担

    // SAFETY: trap::init installed the handler and UART/PLIC are initialized; only SEIE changes, global SIE remains zero.
    unsafe {
        crate::csr::sie::write(crate::csr::sie::read() | crate::csr::sie_bits::SEIE);
    }
    info!("串口输入已切换为中断驱动：UART IRQ 10，256 字节环形缓冲区");
}

fn receive() {
    let mut received = 0;
    let mut dropped = 0;
    {
        let mut ring = RX.exclusive_access();
        loop {
            let status = read8(5);
            if status & 2 != 0 {
                dropped += 1;
            } // 硬件 overrun（至少丢一个）
            if status & 1 == 0 {
                break;
            }
            let byte = read8(0);
            received += 1;
            if !ring.push(byte) {
                dropped += 1;
            }
        }
    }
    crate::stats::add(6, received);
    crate::stats::add(7, dropped);
    if dropped != 0 {
        warn!("串口输入缓冲区溢出：本次至少丢弃 {} 字节", dropped);
    }
    if received != 0 {
        READERS.notify_all();
    }
}

/// 无论从 trap 还是 idle 调用，都必须 complete 每个非零 claim。
pub fn poll_external() -> bool {
    let mut handled = false;
    loop {
        let irq = read32(CLAIM);
        if irq == 0 {
            break;
        }
        handled = true;
        crate::stats::add(5, 1);
        if irq == IRQ {
            receive();
        } else {
            warn!("未识别的外中断 {}", irq);
        }
        write32(CLAIM, irq);
    }
    handled
}

pub fn read_char() -> u8 {
    loop {
        let byte = RX.exclusive_access().pop();
        if let Some(byte) = byte {
            return byte;
        }
        *IO_WAITING.exclusive_access() += 1;
        READERS.wait("io");
        *IO_WAITING.exclusive_access() -= 1;
    }
}
pub fn io_blocked_count() -> usize {
    *IO_WAITING.exclusive_access()
}

pub fn idle_wait() {
    debug_assert_eq!(
        crate::csr::sstatus::read() & crate::csr::sstatus_bits::SIE,
        0
    );
    let enabled = crate::csr::sie::read();
    // 没有用户任务时无需时间片；避免挂起 STIP 导致 WFI 不断立即返回。
    // SAFETY: The idle scheduler holds no RefMut and SIE remains zero; only STIE is masked around WFI, then rearmed and restored.
    // WFI resumes for pending external interrupts without entering a nested S-mode handler.
    unsafe {
        crate::csr::sie::write(enabled & !crate::csr::sie_bits::STIE);
        crate::stats::add(4, 1);
        asm!("wfi", options(nostack));
        crate::timer::set_next_trigger();
        crate::csr::sie::write(enabled);
    }
}
