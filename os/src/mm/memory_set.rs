//! Chapter 7: one shared SV39 space. User slots are not mutually isolated yet.
use super::address::{PhysPageNum, VirtAddr};
use super::frame_allocator::{available, frame_alloc, FrameTracker};
use super::page_table::{MapError, PageTable, PteFlags};
use crate::config::*;
use crate::csr::{satp, sstatus, sstatus_bits};
use crate::sync::UPSafeCell;
use alloc::vec::Vec;

pub struct MemorySet {
    table: PageTable,
    data: Vec<FrameTracker>,
    areas: usize,
}
impl MemorySet {
    fn new() -> Result<Self, MapError> {
        Ok(Self {
            table: PageTable::new()?,
            data: Vec::new(),
            areas: 0,
        })
    }
    fn identical(
        &mut self,
        name: &str,
        start: usize,
        end: usize,
        flags: PteFlags,
    ) -> Result<(), MapError> {
        assert!(start <= end && start.is_multiple_of(PAGE_SIZE) && end.is_multiple_of(PAGE_SIZE));
        info!("  内核空间 {} [{:#x}, {:#x}) {:?}", name, start, end, flags);
        for addr in (start..end).step_by(PAGE_SIZE) {
            let vpn = VirtAddr::new(addr).unwrap().floor();
            self.table
                .map(vpn, PhysPageNum::new(addr / PAGE_SIZE).unwrap(), flags)?;
            let pte = self.table.translate(vpn).unwrap();
            assert_eq!(pte.ppn().value(), addr / PAGE_SIZE);
            assert_eq!(pte.flags(), flags | PteFlags::V);
        }
        self.areas += 1;
        Ok(())
    }
    // Construct an owned area transactionally: failure drops all acquired frames.
    fn framed(start: usize, pages: usize, bytes: &[u8]) -> Result<Self, MapError> {
        assert!(start.is_multiple_of(PAGE_SIZE) && bytes.len() <= pages * PAGE_SIZE);
        let mut set = Self::new()?;
        for i in 0..pages {
            let mut frame = frame_alloc().ok_or(MapError::OutOfMemory)?;
            let offset = i * PAGE_SIZE;
            if offset < bytes.len() {
                let count = (bytes.len() - offset).min(PAGE_SIZE);
                frame.bytes_mut()[..count].copy_from_slice(&bytes[offset..offset + count]);
            }
            set.table.map(
                VirtAddr::new(start + offset).unwrap().floor(),
                frame.ppn(),
                PteFlags::R | PteFlags::W | PteFlags::U,
            )?;
            set.data.push(frame);
        }
        set.areas = 1;
        Ok(set)
    }
    unsafe fn activate(&self) {
        satp::write(self.table.token());
        core::arch::asm!("sfence.vma", options(nostack));
    }
}
static KERNEL_SPACE: UPSafeCell<Option<MemorySet>> = unsafe { UPSafeCell::new(None) };
pub fn live_table_pages() -> usize {
    KERNEL_SPACE
        .exclusive_access()
        .as_ref()
        .unwrap()
        .table
        .table_pages()
}
pub fn init() {
    extern "C" {
        static stext: u8;
        static etext: u8;
        static srodata: u8;
        static erodata: u8;
        static sdata: u8;
        static edata: u8;
        static sbss_with_stack: u8;
        static ebss: u8;
        static ekernel: u8;
    }
    macro_rules! sym {
        ($s:ident) => {
            &raw const $s as usize
        };
    }
    assert!(sym!(ekernel) <= APP_BASE_ADDRESS, "kernel/app overlap");
    assert!(user_stack_region_end() <= MEMORY_END);
    let mut set = MemorySet::new().expect("kernel root OOM");
    let (r, w, x, u) = (PteFlags::R, PteFlags::W, PteFlags::X, PteFlags::U);
    info!("建立内核地址空间（共享恒等映射）：");
    set.identical(".text", sym!(stext), sym!(etext), r | x)
        .unwrap();
    set.identical(".rodata", sym!(srodata), sym!(erodata), r)
        .unwrap();
    set.identical(".data", sym!(sdata), sym!(edata), r | w)
        .unwrap();
    set.identical(".bss+stack", sym!(sbss_with_stack), sym!(ebss), r | w)
        .unwrap();
    set.identical("gap", sym!(ekernel), APP_BASE_ADDRESS, r | w)
        .unwrap();
    set.identical("apps", APP_BASE_ADDRESS, app_region_end(), r | w | x | u)
        .unwrap();
    set.identical(
        "stacks",
        USER_STACK_BASE,
        user_stack_region_end(),
        r | w | u,
    )
    .unwrap();
    set.identical("frames", user_stack_region_end(), MEMORY_END, r | w)
        .unwrap();
    let token = set.table.token();
    let areas = set.areas;
    *KERNEL_SPACE.exclusive_access() = Some(set);
    // The tables remain owned for the entire lifetime of the active satp.
    unsafe {
        KERNEL_SPACE.exclusive_access().as_ref().unwrap().activate();
        sstatus::write(sstatus::read() | sstatus_bits::SUM);
    }
    assert_eq!(satp::read(), token);
    assert_ne!(sstatus::read() & sstatus_bits::SUM, 0);
    info!(
        "分页已开启：satp = {:#x}，{} 个逻辑段，页表自身占 {} 页（已开 SUM）",
        token,
        areas,
        live_table_pages()
    );
}
pub fn selftest() {
    let baseline = available();
    {
        let data: Vec<u8> = (0..PAGE_SIZE + 100).map(|i| (i % 251) as u8).collect();
        let set = MemorySet::framed(0x1_0000_0000, 3, &data).unwrap();
        for (i, frame) in set.data.iter().enumerate() {
            let pte = set
                .table
                .translate(
                    VirtAddr::new(0x1_0000_0000 + i * PAGE_SIZE)
                        .unwrap()
                        .floor(),
                )
                .unwrap();
            assert_eq!(pte.ppn(), frame.ppn());
            assert_eq!(
                pte.flags(),
                PteFlags::R | PteFlags::W | PteFlags::U | PteFlags::V
            );
            for (j, &b) in frame.bytes().iter().enumerate() {
                assert_eq!(b, data.get(i * PAGE_SIZE + j).copied().unwrap_or(0));
            }
        }
    }
    assert_eq!(available(), baseline);
    info!("地址空间自检通过：Framed 映射、跨页拷贝、RAII 整体回收均正确");
}
