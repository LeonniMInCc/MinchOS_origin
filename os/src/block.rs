//! Polled virtio-mmio block transport. DMA never points into a process kernel stack.
use alloc::sync::Arc;
use core::{
    cell::UnsafeCell,
    ptr::{addr_of, addr_of_mut, read_volatile, write_volatile},
    sync::atomic::{fence, AtomicUsize, Ordering},
};
use easy_fs::{BlockDevice, Mutex};
const N: usize = 8;
const NEXT: u16 = 1;
const WRITE: u16 = 2;
fn dma_fence() {
    fence(Ordering::SeqCst);
    // Include MMIO input/output domains, not only normal RAM read/write ordering.
    // SAFETY: fence iorw orders DMA RAM and MMIO; it touches no Rust references or stack.
    unsafe {
        core::arch::asm!("fence iorw, iorw", options(nostack));
    }
}
#[repr(C)]
#[derive(Clone, Copy)]
struct Desc {
    addr: u64,
    len: u32,
    flags: u16,
    next: u16,
}
#[repr(C)]
struct Avail {
    flags: u16,
    idx: u16,
    ring: [u16; N],
    event: u16,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct UsedElem {
    id: u32,
    len: u32,
}
#[repr(C)]
struct Used {
    flags: u16,
    idx: u16,
    ring: [UsedElem; N],
    event: u16,
}
// Legacy: desc+avail in page 0, used at the next page boundary.
#[repr(C, align(4096))]
struct Queue {
    desc: [Desc; N],
    avail: Avail,
    pad: [u8; 4096 - N * 16 - (6 + 2 * N)],
    used: Used,
}
#[repr(C)]
struct Header {
    kind: u32,
    reserved: u32,
    sector: u64,
}
#[repr(C, align(4096))]
struct Dma {
    queue: Queue,
    header: Header,
    data: [u8; 512],
    status: u8,
}
struct Shared(UnsafeCell<Dma>);
const _: () = assert!(core::mem::offset_of!(Queue, used) == 4096);
const _: () = assert!(core::mem::align_of::<Dma>() == 4096);
const _: () = assert!(core::mem::size_of::<Header>() == 16);
// Only accessed under IO_LOCK, including init. Device ownership is bounded by used.idx.
// SAFETY: IO_LOCK serializes all CPU DMA access (including setup); used.idx and fences transfer device ownership; timeout poisons reuse.
unsafe impl Sync for Shared {}
static DMA: Shared = Shared(UnsafeCell::new(Dma {
    queue: Queue {
        desc: [Desc {
            addr: 0,
            len: 0,
            flags: 0,
            next: 0,
        }; N],
        avail: Avail {
            flags: 1,
            idx: 0,
            ring: [0; N],
            event: 0,
        },
        pad: [0; 4096 - N * 16 - (6 + 2 * N)],
        used: Used {
            flags: 0,
            idx: 0,
            ring: [UsedElem { id: 0, len: 0 }; N],
            event: 0,
        },
    },
    header: Header {
        kind: 0,
        reserved: 0,
        sector: 0,
    },
    data: [0; 512],
    status: 0,
}));
static IO_LOCK: Mutex<()> = Mutex::new(());
static DEVICE: Mutex<Option<Arc<VirtioBlock>>> = Mutex::new(None);
static READS: AtomicUsize = AtomicUsize::new(0);
static WRITES: AtomicUsize = AtomicUsize::new(0);
#[derive(Debug)]
pub enum Error {
    Missing,
    Version,
    Features,
    Queue,
    Timeout,
    Status(u8),
    Bounds,
    ReadOnly,
    Completion,
}
pub struct VirtioBlock {
    base: usize,
    pub capacity: usize,
    read_only: bool,
}
impl VirtioBlock {
    fn r(&self, off: usize) -> u32 {
        // SAFETY: base is a mapped QEMU virt slot; private callers use aligned u32 register offsets within that slot.
        unsafe { read_volatile((self.base + off) as *const u32) }
    }
    fn w(&self, off: usize, v: u32) {
        // SAFETY: base is a mapped QEMU virt slot; private callers use aligned u32 register offsets within that slot.
        unsafe {
            write_volatile((self.base + off) as *mut u32, v);
        }
    }
    fn address(&self, off: usize, a: usize) {
        self.w(off, a as u32);
        self.w(off + 4, (a as u64 >> 32) as u32);
    }
    fn setup(base: usize) -> Result<Self, Error> {
        let mut dev = Self {
            base,
            capacity: 0,
            read_only: false,
        };
        let version = dev.r(4);
        if version != 1 && version != 2 {
            return Err(Error::Version);
        }
        dev.w(0x70, 0);
        for i in 0..100_000 {
            if dev.r(0x70) == 0 {
                break;
            }
            if i == 99_999 {
                return Err(Error::Timeout);
            }
        }
        dev.w(0x70, 1);
        dev.w(0x70, 3);
        dev.w(0x14, 0);
        let low = dev.r(0x10);
        dev.read_only = low & (1 << 5) != 0;
        dev.w(0x24, 0);
        dev.w(0x20, low & (1 << 5)); // no indirect/event idx, packed ring or writeback features
        if version == 2 {
            dev.w(0x14, 1);
            if dev.r(0x10) & 1 == 0 {
                return Err(Error::Features);
            }
            dev.w(0x24, 1);
            dev.w(0x20, 1); // VIRTIO_F_VERSION_1 (bit 32)
            dev.w(0x70, 11);
            if dev.r(0x70) & 8 == 0 {
                return Err(Error::Features);
            }
        } else {
            dev.w(0x28, 4096);
        }
        dev.w(0x30, 0);
        if dev.r(0x34) < N as u32 {
            return Err(Error::Queue);
        }
        dev.w(0x38, N as u32);
        // SAFETY: init holds IO_LOCK; DMA is permanent page-aligned identity-mapped RAM; addr_of_mut creates no reference.
        let q = unsafe { addr_of_mut!((*DMA.0.get()).queue) };
        if version == 1 {
            dev.w(0x3c, 4096);
            dev.w(0x40, (q as usize >> 12) as u32);
        } else {
            // SAFETY: q points into the live static DMA queue; repr(C) fields are in bounds and only their addresses are published.
            unsafe {
                dev.address(0x80, addr_of!((*q).desc) as usize);
                dev.address(0x90, addr_of!((*q).avail) as usize);
                dev.address(0xa0, addr_of!((*q).used) as usize);
            }
            dev.w(0x44, 1);
        }
        // Generation guard for config reads (modern); legacy read high/low/high.
        let mut capacity = None;
        for _ in 0..1000 {
            let gen = dev.r(0xfc);
            let hi = dev.r(0x104);
            let lo = dev.r(0x100);
            if hi == dev.r(0x104) && (version == 1 || gen == dev.r(0xfc)) {
                capacity = Some((u64::from(hi) << 32) | u64::from(lo));
                break;
            }
        }
        dev.capacity =
            usize::try_from(capacity.ok_or(Error::Timeout)?).map_err(|_| Error::Bounds)?;
        if dev.capacity == 0 {
            return Err(Error::Bounds);
        }
        dma_fence();
        dev.w(0x70, if version == 2 { 15 } else { 7 });
        Ok(dev)
    }
    fn request(&self, id: usize, buf: &mut [u8], write: bool) -> Result<(), Error> {
        if id >= self.capacity || buf.len() != 512 {
            return Err(Error::Bounds);
        }
        if write && self.read_only {
            return Err(Error::ReadOnly);
        }
        let _guard = IO_LOCK.lock();
        if self.r(0x70) & (64 | 128) != 0 {
            return Err(Error::Completion);
        }
        // Raw volatile accesses: never create a Rust reference spanning device-owned writes.
        // SAFETY: IO_LOCK excludes other CPU requests; static DMA outlives the device. buf is a separate 512-byte slice; copies do not overlap.
        // Fences bracket publishing avail.idx and observing used.idx; raw volatile accesses avoid references across DMA.
        // Timeout/completion failure poisons the device before this buffer can be reused.
        unsafe {
            let dma = DMA.0.get();
            let q = addr_of_mut!((*dma).queue);
            let used = read_volatile(addr_of!((*q).used.idx));
            write_volatile(
                addr_of_mut!((*dma).header),
                Header {
                    kind: if write { 1 } else { 0 },
                    reserved: 0,
                    sector: id as u64,
                },
            );
            if write {
                core::ptr::copy_nonoverlapping(
                    buf.as_ptr(),
                    addr_of_mut!((*dma).data).cast::<u8>(),
                    512,
                );
            }
            write_volatile(addr_of_mut!((*dma).status), 255);
            let desc = [
                Desc {
                    addr: addr_of!((*dma).header) as u64,
                    len: 16,
                    flags: NEXT,
                    next: 1,
                },
                Desc {
                    addr: addr_of!((*dma).data) as u64,
                    len: 512,
                    flags: if write { NEXT } else { NEXT | WRITE },
                    next: 2,
                },
                Desc {
                    addr: addr_of!((*dma).status) as u64,
                    len: 1,
                    flags: WRITE,
                    next: 0,
                },
            ];
            for (i, d) in desc.into_iter().enumerate() {
                write_volatile(addr_of_mut!((*q).desc[i]), d);
            }
            let avail = read_volatile(addr_of!((*q).avail.idx));
            write_volatile(addr_of_mut!((*q).avail.ring[avail as usize % N]), 0);
            dma_fence();
            write_volatile(addr_of_mut!((*q).avail.idx), avail.wrapping_add(1));
            dma_fence();
            self.w(0x50, 0);
            let mut done = false;
            for _ in 0..10_000_000 {
                if read_volatile(addr_of!((*q).used.idx)) != used {
                    done = true;
                    break;
                }
                core::hint::spin_loop();
            }
            if !done {
                self.w(0x70, self.r(0x70) | 128);
                return Err(Error::Timeout);
            } // poison; never reuse DMA after timeout
            dma_fence();
            let elem = read_volatile(addr_of!((*q).used.ring[used as usize % N]));
            if elem.id != 0 {
                self.w(0x70, self.r(0x70) | 128);
                return Err(Error::Completion);
            }
            let status = read_volatile(addr_of!((*dma).status));
            self.w(0x64, self.r(0x60));
            if status != 0 {
                return Err(Error::Status(status));
            }
            if elem.len != if write { 1 } else { 513 } {
                error!(
                    "virtio short DMA completion: {} bytes, expected {}",
                    elem.len,
                    if write { 1 } else { 513 }
                );
                self.w(0x70, self.r(0x70) | 128);
                return Err(Error::Completion);
            }
            if !write {
                core::ptr::copy_nonoverlapping(
                    addr_of!((*dma).data).cast::<u8>(),
                    buf.as_mut_ptr(),
                    512,
                );
                READS.fetch_add(1, Ordering::Relaxed);
            } else {
                WRITES.fetch_add(1, Ordering::Relaxed);
            }
        }
        Ok(())
    }
}
impl BlockDevice for VirtioBlock {
    fn read_block(&self, id: usize, buf: &mut [u8]) {
        self.request(id, buf, false)
            .unwrap_or_else(|e| panic!("virtio read: {}", error_name(e)));
    }
    fn write_block(&self, id: usize, buf: &[u8]) {
        assert_eq!(buf.len(), 512);
        let mut copy = [0; 512];
        copy.copy_from_slice(buf);
        self.request(id, &mut copy, true)
            .unwrap_or_else(|e| panic!("virtio write: {}", error_name(e)));
    }
}
fn error_name(e: Error) -> &'static str {
    match e {
        Error::Status(s) => {
            if s == 1 {
                "IOERR"
            } else {
                "UNSUPP/status"
            }
        }
        Error::Timeout => "timeout",
        Error::Bounds => "bounds",
        Error::ReadOnly => "read-only",
        _ => "transport",
    }
}
pub fn init() {
    let _guard = IO_LOCK.lock();
    let mut found = Err(Error::Missing);
    for slot in 0..8 {
        let base = 0x10001000 + slot * 0x1000;
        // SAFETY: QEMU virt maps these eight MMIO slots in the kernel; offsets 0, 4, 8 are aligned u32 registers.
        let r = |off| unsafe { read_volatile((base + off) as *const u32) };
        if r(0) == 0x74726976 && r(8) == 2 {
            found = VirtioBlock::setup(base);
            if let Ok(d) = &found {
                info!(
                    "virtio-blk：槽位 {}（{:#x}），MMIO v{}，容量 {} 扇区",
                    slot,
                    base,
                    r(4),
                    d.capacity
                );
            }
            break;
        }
    }
    drop(_guard);
    let Ok(device) = found else {
        info!("virtio-blk unavailable: {:?}", found.err());
        return;
    };
    let device = Arc::new(device);
    *DEVICE.lock() = Some(device);
    report();
}
pub fn device() -> Option<(Arc<dyn BlockDevice>, usize)> {
    let d = DEVICE.lock().clone()?;
    let capacity = d.capacity;
    Some((d, capacity))
}
pub fn process_context_check() {
    static CHECKED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
    if CHECKED.swap(true, Ordering::Relaxed) {
        return;
    }
    if let Some(d) = DEVICE.lock().as_ref() {
        let sp: usize;
        // SAFETY: mv only copies sp into a declared output register; no memory or stack is modified.
        unsafe {
            core::arch::asm!("mv {}, sp", out(reg) sp, options(nomem, nostack));
        }
        assert!(
            sp > 0xffff_0000_0000_0000,
            "selftest must run on a process kernel stack"
        );
        let mut b = [0; 512];
        assert!(matches!(
            d.request(d.capacity, &mut b, false),
            Err(Error::Bounds)
        ));
        assert!(matches!(
            d.request(0, &mut b[..511], false),
            Err(Error::Bounds)
        ));
        d.read_block(0, &mut b);
        assert_eq!(
            u32::from_le_bytes(b[..4].try_into().unwrap()),
            easy_fs::EFS_MAGIC
        );
        // Same bytes back: exercises write DMA on a high virtual process kernel stack without changing layout.
        let expected = b;
        d.write_block(0, &b);
        b.fill(0);
        d.read_block(0, &mut b);
        assert_eq!(b, expected, "process-context full-block DMA roundtrip");
        assert_eq!(
            u32::from_le_bytes(b[..4].try_into().unwrap()),
            easy_fs::EFS_MAGIC
        );
        info!(
            "进程上下文 DMA 自检通过：sp={:#x}，栈缓冲读写，经静态 bounce buffer",
            sp
        );
        report();
    }
}
fn report() {
    info!(
        "virtio I/O：read={} write={}；block_cache_stats={:?}",
        READS.load(Ordering::Relaxed),
        WRITES.load(Ordering::Relaxed),
        easy_fs::block_cache_stats()
    );
}
