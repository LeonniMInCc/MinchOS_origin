//! Stack allocation with private, non-cloneable RAII ownership.
use super::address::{PhysAddr, PhysPageNum};
use crate::sync::UPSafeCell;
use alloc::vec::Vec;

pub(super) struct StackFrameAllocator {
    start: usize,
    current: usize,
    end: usize,
    recycled: Vec<usize>,
}
impl StackFrameAllocator {
    pub const fn new(start: usize, end: usize) -> Self {
        assert!(start <= end);
        Self {
            start,
            current: start,
            end,
            recycled: Vec::new(),
        }
    }
    pub fn alloc(&mut self) -> Option<usize> {
        self.recycled.pop().or_else(|| {
            if self.current == self.end {
                None
            } else {
                let ppn = self.current;
                self.current += 1;
                Some(ppn)
            }
        })
    }
    pub fn dealloc(&mut self, ppn: usize) -> Result<(), &'static str> {
        if ppn < self.start || ppn >= self.current || self.recycled.contains(&ppn) {
            return Err("invalid or double free");
        }
        self.recycled.push(ppn);
        Ok(())
    }
    pub fn available(&self) -> usize {
        self.end - self.current + self.recycled.len()
    }
}
static ALLOCATOR: UPSafeCell<StackFrameAllocator> =
    unsafe { UPSafeCell::new(StackFrameAllocator::new(0, 0)) };

pub fn init() {
    extern "C" {
        static ekernel: u8;
    }
    let start = core::cmp::max(
        &raw const ekernel as usize,
        crate::config::user_stack_region_end(),
    );
    let start = PhysAddr::new(start).unwrap().ceil().unwrap().value();
    let end = PhysAddr::new(crate::config::MEMORY_END)
        .unwrap()
        .floor()
        .value();
    let mut allocator = ALLOCATOR.exclusive_access();
    assert_eq!(allocator.end, 0, "frame allocator initialized twice");
    *allocator = StackFrameAllocator::new(start, end);
    // Reserve bookkeeping before handing out frames: Drop must not allocate.
    allocator.recycled.reserve_exact(end - start);
    info!(
        "物理页帧分配器就绪：[{:#x}, {:#x}) {} pages",
        start << 12,
        end << 12,
        allocator.available()
    );
}
pub fn audit(live_tables: usize) {
    let allocator = ALLOCATOR.exclusive_access();
    assert_eq!(
        allocator.available() + live_tables,
        allocator.end - allocator.start
    );
    info!(
        "shutdown 页帧核对：total={} available={} live_kernel_tables={} 完全一致，无泄漏",
        allocator.end - allocator.start,
        allocator.available(),
        live_tables
    );
}
pub fn available() -> usize {
    ALLOCATOR.exclusive_access().available()
}
pub struct FrameTracker {
    ppn: PhysPageNum,
}
impl FrameTracker {
    fn new(ppn: PhysPageNum) -> Self {
        let mut frame = Self { ppn };
        frame.bytes_mut().fill(0);
        frame
    }
    pub fn ppn(&self) -> PhysPageNum {
        self.ppn
    }
    pub fn bytes(&self) -> &[u8; 4096] {
        // The only tracker for this allocated RAM page; bare physical addressing.
        unsafe { &*(self.ppn.addr().value() as *const [u8; 4096]) }
    }
    pub fn bytes_mut(&mut self) -> &mut [u8; 4096] {
        unsafe { &mut *(self.ppn.addr().value() as *mut [u8; 4096]) }
    }
}
impl Drop for FrameTracker {
    fn drop(&mut self) {
        ALLOCATOR
            .exclusive_access()
            .dealloc(self.ppn.value())
            .expect("invalid frame owner");
    }
}
pub fn frame_alloc() -> Option<FrameTracker> {
    let ppn = ALLOCATOR.exclusive_access().alloc()?;
    Some(FrameTracker::new(PhysPageNum::new(ppn).unwrap()))
}
