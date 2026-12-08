//! Independent owned address spaces, supervisor physical aliases, SUM always off.
use super::address::{PhysPageNum, VirtAddr, VirtPageNum};
use super::elf::{ElfFile, PF_R, PF_W, PF_X, PT_LOAD};
use super::frame_allocator::{available, frame_alloc, FrameTracker};
use super::page_table::{MapError, PageTable, PteFlags};
use crate::config::*;
use crate::csr::{satp, sstatus, sstatus_bits};
use crate::sync::UPSafeCell;
use alloc::vec::Vec;

#[derive(Clone, Copy)]
pub struct VPNRange {
    start: usize,
    end: usize,
}
impl VPNRange {
    pub fn new(start: usize, end: usize) -> Result<Self, MapError> {
        if start >= end || VirtAddr::new(start).is_err() || VirtAddr::new(end).is_err() {
            return Err(MapError::InvalidRange);
        }
        Ok(Self {
            start: VirtAddr::new(start).unwrap().floor().value(),
            end: VirtAddr::new(end)
                .unwrap()
                .ceil()
                .map_err(|_| MapError::InvalidRange)?
                .value(),
        })
    }
    pub fn iter(self) -> impl Iterator<Item = VirtPageNum> {
        (self.start..self.end).map(|v| VirtPageNum::new(v).unwrap())
    }
}
#[derive(Clone, Copy, PartialEq)]
pub enum MapType {
    Identical,
    Framed,
}
pub struct MapArea {
    range: VPNRange,
    start: usize,
    end: usize,
    kind: MapType,
    flags: PteFlags,
    frames: Vec<FrameTracker>,
    owner: Option<usize>,
}
impl MapArea {
    pub fn new(
        start: usize,
        end: usize,
        kind: MapType,
        flags: PteFlags,
        owner: Option<usize>,
    ) -> Result<Self, MapError> {
        Ok(Self {
            range: VPNRange::new(start, end)?,
            start,
            end,
            kind,
            flags,
            frames: Vec::new(),
            owner,
        })
    }
    fn copy_data(&mut self, data: &[u8]) -> Result<(), MapError> {
        if self.kind != MapType::Framed || data.len() > self.end - self.start {
            return Err(MapError::InvalidRange);
        }
        let mut offset = self.start % PAGE_SIZE;
        let mut copied = 0;
        for frame in &mut self.frames {
            let n = (PAGE_SIZE - offset).min(data.len() - copied);
            frame.bytes_mut()[offset..offset + n].copy_from_slice(&data[copied..copied + n]);
            copied += n;
            offset = 0;
        }
        Ok(())
    }
}
pub struct MemorySet {
    table: PageTable,
    areas: Vec<MapArea>,
}
impl MemorySet {
    pub fn deep_copy(&self, id: usize) -> Result<Self, &'static str> {
        let mut copy = Self::new().map_err(|_| "fork root OOM")?;
        copy.map_trampoline().map_err(|_| "fork trampoline OOM")?;
        for area in &self.areas {
            let new = MapArea::new(area.start, area.end, area.kind, area.flags, Some(id))
                .map_err(|_| "fork range")?;
            copy.push(new, &[]).map_err(|_| "fork OOM")?;
            let dest = copy.areas.last_mut().unwrap();
            for (src, dst) in area.frames.iter().zip(dest.frames.iter_mut()) {
                assert_ne!(src.ppn(), dst.ppn());
                dst.bytes_mut().copy_from_slice(src.bytes());
            }
        }
        Ok(copy)
    }
    /// Validate the WHOLE range before modifying a single byte (including page crossings).
    pub fn write_user(&mut self, id: usize, start: usize, bytes: &[u8]) -> Option<()> {
        self.user_bytes(id, start, bytes.len(), PteFlags::W)?;
        for (i, byte) in bytes.iter().enumerate() {
            let pos = start.checked_add(i)?;
            let vpn = VirtAddr::new(pos).ok()?.floor().value();
            let area = self
                .areas
                .iter_mut()
                .find(|a| a.owner == Some(id) && a.range.start <= vpn && vpn < a.range.end)?;
            area.frames[vpn - area.range.start].bytes_mut()[pos % PAGE_SIZE] = *byte;
        }
        Some(())
    }
    pub fn token(&self) -> usize {
        self.table.token()
    }
    pub fn physical(&self, address: usize) -> Option<usize> {
        self.table
            .translate_va(VirtAddr::new(address).ok()?)
            .map(|p| p.value())
    }
    fn map_trampoline(&mut self) -> Result<(), MapError> {
        extern "C" {
            static strampoline: u8;
        }
        let pa = &raw const strampoline as usize;
        assert_eq!(pa % PAGE_SIZE, 0);
        self.table.map(
            VirtAddr::new(TRAMPOLINE).unwrap().floor(),
            PhysPageNum::new(pa / PAGE_SIZE).unwrap(),
            PteFlags::R | PteFlags::X,
        )
    }
    /// The callback cannot return a borrowed context. Its unique frame owner
    /// remains borrowed throughout, and no reference crosses a task switch.
    pub fn with_trap<R>(&mut self, f: impl FnOnce(&mut crate::trap::TrapContext) -> R) -> R {
        let area = self
            .areas
            .iter_mut()
            .find(|a| a.start == TRAP_CONTEXT)
            .unwrap();
        let bytes = area.frames[0].bytes_mut();
        // Frame starts are page-aligned; repr(C) layout fits one page.
        f(unsafe { &mut *(bytes.as_mut_ptr() as *mut crate::trap::TrapContext) })
    }
    pub fn protection_test(&self, id: usize) {
        let (bottom, _) = user_stack_range(id);
        assert!(self.physical(bottom - PAGE_SIZE).is_none());
        assert!(self.physical(0x80200000).is_none());
        let trampoline = self
            .table
            .translate(VirtAddr::new(TRAMPOLINE).unwrap().floor())
            .unwrap();
        let context = self
            .table
            .translate(VirtAddr::new(TRAP_CONTEXT).unwrap().floor())
            .unwrap();
        assert_eq!(trampoline.flags(), PteFlags::V | PteFlags::R | PteFlags::X);
        assert_eq!(context.flags(), PteFlags::V | PteFlags::R | PteFlags::W);
        assert_eq!(kernel_physical(TRAMPOLINE), self.physical(TRAMPOLINE));
        assert!(self.user_bytes(id, TRAP_CONTEXT, 8, PteFlags::R).is_none());
        assert!(self.user_bytes(id, TRAMPOLINE, 8, PteFlags::R).is_none());
        assert!(self
            .user_bytes(id, usize::MAX - 3, 8, PteFlags::R)
            .is_none());
        assert!(self
            .user_bytes(id, APP_BASE_ADDRESS, APP_SIZE_LIMIT + 1, PteFlags::R)
            .is_none());
        assert!(self
            .user_bytes(id, APP_BASE_ADDRESS, 8, PteFlags::W)
            .is_none());
        assert!(self.user_bytes(id, bottom - 1, 2, PteFlags::R).is_none());
    }

    pub fn new() -> Result<Self, MapError> {
        Ok(Self {
            table: PageTable::new()?,
            areas: Vec::new(),
        })
    }
    pub fn push(&mut self, mut area: MapArea, data: &[u8]) -> Result<(), MapError> {
        if area.range.iter().any(|v| self.table.translate(v).is_some()) {
            return Err(MapError::AlreadyMapped);
        }
        if area.kind == MapType::Framed {
            for _ in area.range.iter() {
                area.frames
                    .push(frame_alloc().ok_or(MapError::OutOfMemory)?);
            }
            area.copy_data(data)?;
        } else if !data.is_empty() {
            return Err(MapError::InvalidRange);
        }
        for (i, vpn) in area.range.iter().enumerate() {
            let ppn = if area.kind == MapType::Identical {
                PhysPageNum::new(vpn.value()).unwrap()
            } else {
                area.frames[i].ppn()
            };
            if let Err(e) = self.table.map(vpn, ppn, area.flags) {
                for previous in area.range.iter().take(i) {
                    self.table.unmap(previous).unwrap();
                }
                self.table.reclaim_empty();
                return Err(e);
            }
        }
        self.areas.push(area);
        Ok(())
    }
    pub fn insert_framed_area(
        &mut self,
        start: usize,
        end: usize,
        flags: PteFlags,
        owner: usize,
    ) -> Result<(), MapError> {
        self.push(
            MapArea::new(start, end, MapType::Framed, flags, Some(owner))?,
            &[],
        )
    }
    fn identical(
        &mut self,
        name: &str,
        start: usize,
        end: usize,
        flags: PteFlags,
    ) -> Result<(), MapError> {
        if start == end {
            return Ok(());
        }
        assert!(start.is_multiple_of(PAGE_SIZE) && end.is_multiple_of(PAGE_SIZE));
        self.push(
            MapArea::new(start, end, MapType::Identical, flags, None)?,
            &[],
        )?;
        for addr in (start..end).step_by(PAGE_SIZE) {
            let pte = self
                .table
                .translate(VirtAddr::new(addr).unwrap().floor())
                .unwrap();
            assert_eq!(pte.ppn().addr().value(), addr);
            assert_eq!(pte.flags(), flags | PteFlags::V);
        }
        info!("内核空间 {} [{:#x}, {:#x}) {:?}", name, start, end, flags);
        Ok(())
    }
    pub fn from_elf(bytes: &[u8], id: usize) -> Result<(Self, usize), &'static str> {
        let elf = ElfFile::parse(bytes)?;
        elf.validate_slot(APP_BASE_ADDRESS, APP_SIZE_LIMIT)?;
        let mut set = Self::new().map_err(|_| "ELF root OOM")?;
        set.map_trampoline().map_err(|_| "ELF trampoline OOM")?;
        set.insert_framed_area(TRAP_CONTEXT, TRAMPOLINE, PteFlags::R | PteFlags::W, id)
            .map_err(|_| "context OOM")?;
        for ph in elf
            .program_headers()
            .filter(|p| p.p_type == PT_LOAD && p.memsz != 0)
        {
            if ph.flags & !7 != 0
                || ph.flags & (PF_W | PF_X) == (PF_W | PF_X)
                || ph.flags & PF_R == 0
            {
                return Err("unsafe ELF permissions");
            }
            let [r, w, x] = super::elf::flags_str(ph.flags);
            debug!(
                "ELF segment {}{}{} VA={:#x} size={}",
                r, w, x, ph.vaddr, ph.memsz
            );
            let mut flags = PteFlags::U | PteFlags::R;
            if ph.flags & PF_W != 0 {
                flags = flags | PteFlags::W;
            }
            if ph.flags & PF_X != 0 {
                flags = flags | PteFlags::X;
            }
            let area = MapArea::new(
                ph.vaddr,
                ph.vaddr + ph.memsz,
                MapType::Framed,
                flags,
                Some(id),
            )
            .map_err(|_| "ELF range")?;
            set.push(area, elf.segment_data(&ph).unwrap())
                .map_err(|_| "ELF map overlap/OOM")?;
            for offset in 0..ph.memsz {
                let va = VirtAddr::new(ph.vaddr + offset).unwrap();
                let pte = set.table.translate(va.floor()).unwrap();
                assert_eq!(pte.flags(), flags | PteFlags::V);
                let pa = set.table.translate_va(va).unwrap().value();
                assert_eq!(
                    unsafe { *(pa as *const u8) },
                    elf.segment_data(&ph)
                        .unwrap()
                        .get(offset)
                        .copied()
                        .unwrap_or(0)
                );
            }
        }
        let (bottom, top) = user_stack_range(id);
        set.insert_framed_area(bottom, top, PteFlags::R | PteFlags::W | PteFlags::U, id)
            .map_err(|_| "stack OOM")?;
        info!(
            "ELF USER permissions and zero BSS verified: app {} entry={:#x}",
            id,
            elf.entry()
        );
        Ok((set, elf.entry()))
    }
    fn append(&mut self, mut other: Self) -> Result<(), MapError> {
        let base = self.areas.len();
        // Frames are transferred only after every leaf succeeds. Roll back all leaves on error.
        let mut mapped = Vec::new();
        for area in &other.areas {
            for (i, vpn) in area.range.iter().enumerate() {
                if let Err(e) = self.table.map(vpn, area.frames[i].ppn(), area.flags) {
                    for v in mapped {
                        self.table.unmap(v).unwrap();
                    }
                    self.table.reclaim_empty();
                    assert_eq!(base, self.areas.len());
                    return Err(e);
                }
                mapped.push(vpn);
            }
        }
        self.areas.append(&mut other.areas);
        unsafe {
            core::arch::asm!("sfence.vma", "fence.i", options(nostack));
        }
        Ok(())
    }
    fn remove_user(&mut self, id: usize) {
        for area in self.areas.iter().filter(|a| a.owner == Some(id)) {
            for vpn in area.range.iter() {
                self.table.unmap(vpn).unwrap();
            }
        }
        unsafe {
            core::arch::asm!("sfence.vma", options(nostack));
        }
        self.areas.retain(|a| a.owner != Some(id));
        self.table.reclaim_empty();
        unsafe {
            core::arch::asm!("sfence.vma", options(nostack));
        }
    }
    pub fn user_bytes(
        &self,
        id: usize,
        start: usize,
        len: usize,
        flags: PteFlags,
    ) -> Option<Vec<u8>> {
        assert_sum_off();
        let end = start.checked_add(len)?;
        if len > APP_SIZE_LIMIT {
            return None;
        }
        let mut result = Vec::new();
        let mut pos = start;
        while pos < end {
            let va = VirtAddr::new(pos).ok()?;
            let vpn = va.floor();
            let area = self.areas.iter().find(|a| {
                a.owner == Some(id) && a.range.start <= vpn.value() && vpn.value() < a.range.end
            })?;
            let pte = self.table.translate(vpn)?;
            if !pte.flags().contains(flags | PteFlags::U) {
                return None;
            }
            let frame = &area.frames[vpn.value() - area.range.start];
            assert_eq!(pte.ppn(), frame.ppn());
            let offset = pos % PAGE_SIZE;
            let n = (end - pos).min(PAGE_SIZE - offset);
            result.extend_from_slice(&frame.bytes()[offset..offset + n]);
            pos += n;
        }
        Some(result)
    }
}
static KERNEL_SPACE: UPSafeCell<Option<MemorySet>> = unsafe { UPSafeCell::new(None) };
pub fn assert_sum_off() {
    assert_eq!(sstatus::read() & (sstatus_bits::SUM | sstatus_bits::SIE), 0);
}
pub fn compact_metadata() {
    let mut space = KERNEL_SPACE.exclusive_access();
    let set = space.as_mut().unwrap();
    set.areas.shrink_to_fit();
    set.table.compact_metadata();
}
pub fn live_table_pages() -> usize {
    KERNEL_SPACE
        .exclusive_access()
        .as_ref()
        .unwrap()
        .table
        .table_pages()
}
pub fn kernel_token() -> usize {
    KERNEL_SPACE.exclusive_access().as_ref().unwrap().token()
}
pub fn kernel_physical(address: usize) -> Option<usize> {
    KERNEL_SPACE
        .exclusive_access()
        .as_ref()
        .unwrap()
        .physical(address)
}
pub fn alloc_kernel_stack(id: usize) -> usize {
    let (bottom, top) = kernel_stack_position(id);
    let mut space = KERNEL_SPACE.exclusive_access();
    let set = space.as_mut().unwrap();
    set.insert_framed_area(bottom, top, PteFlags::R | PteFlags::W, id)
        .unwrap();
    assert!(set.physical(bottom - PAGE_SIZE).is_none());
    unsafe {
        core::arch::asm!("sfence.vma", options(nostack));
    }
    top
}
/// The owning process must be stopped; caller must be on a DIFFERENT stack.
pub fn free_kernel_stack(id: usize) {
    KERNEL_SPACE
        .exclusive_access()
        .as_mut()
        .unwrap()
        .remove_user(id);
}
pub fn enable_paging() {
    let space = KERNEL_SPACE.exclusive_access();
    let set = space.as_ref().unwrap();
    let token = set.table.token();
    unsafe {
        sstatus::write(sstatus::read() & !(sstatus_bits::SUM | sstatus_bits::SIE));
        satp::write(token);
        core::arch::asm!("sfence.vma", options(nostack));
    }
    assert_eq!(satp::read(), token);
    assert_sum_off();
    info!(
        "分页已开启：satp = {:#x}，{} 个逻辑段，SUM 保持关闭",
        token,
        set.areas.len()
    );
}
pub fn init_kernel_space() {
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

    info!("建立内核地址空间：内核权限按链接段，用户页使用独立物理帧");
    let mut set = MemorySet::new().unwrap();
    let (r, w, x) = (PteFlags::R, PteFlags::W, PteFlags::X);
    set.identical(".text", sym!(stext), sym!(etext), r | x)
        .unwrap();
    set.identical(".rodata", sym!(srodata), sym!(erodata), r)
        .unwrap();
    set.identical(".data", sym!(sdata), sym!(edata), r | w)
        .unwrap();
    set.identical(".bss+stack", sym!(sbss_with_stack), sym!(ebss), r | w)
        .unwrap();
    set.identical("frames", sym!(ekernel), MEMORY_END, r | w)
        .unwrap();
    set.map_trampoline().unwrap();
    assert!(set.areas.iter().all(|a| !a.flags.contains(PteFlags::U)));
    *KERNEL_SPACE.exclusive_access() = Some(set);
    enable_paging();
}
pub fn selftest() {
    let baseline = available();
    {
        let mut set = MemorySet::new().unwrap();
        let data: Vec<u8> = (0..PAGE_SIZE + 100).map(|i| (i % 251) as u8).collect();
        let start = 0x1_0000_0000 + PAGE_SIZE - 7;
        set.push(
            MapArea::new(
                start,
                start + PAGE_SIZE * 2,
                MapType::Framed,
                PteFlags::R | PteFlags::W | PteFlags::U,
                Some(0),
            )
            .unwrap(),
            &data,
        )
        .unwrap();
        for off in 0..PAGE_SIZE * 2 {
            let pa = set
                .table
                .translate_va(VirtAddr::new(start + off).unwrap())
                .unwrap()
                .value();
            assert_eq!(
                unsafe { *(pa as *const u8) },
                data.get(off).copied().unwrap_or(0)
            );
        }
        let before = available();
        assert_eq!(
            set.insert_framed_area(start, start + 42, PteFlags::R, 0),
            Err(MapError::AlreadyMapped)
        );
        assert_eq!(available(), before);
        assert_eq!(
            set.user_bytes(0, start, data.len(), PteFlags::R).unwrap(),
            data
        );
        assert!(set.user_bytes(1, start, 1, PteFlags::R).is_none());
        assert!(set.user_bytes(0, usize::MAX, 2, PteFlags::R).is_none());
        assert!(set.user_bytes(0, start, 1, PteFlags::X).is_none());
        let before = available();
        assert_eq!(
            set.insert_framed_area(0x2_0000_0000, 0x2_0000_2000, PteFlags::W, 0),
            Err(MapError::InvalidFlags)
        );
        assert_eq!(available(), before);
        // Force failure AFTER one successful mapping; existing area must survive.
        let before = available();
        let mut incoming = MemorySet::new().unwrap();
        incoming
            .insert_framed_area(0x2_0000_0000, 0x2_0000_1000, PteFlags::R, 1)
            .unwrap();
        incoming
            .insert_framed_area(start, start + 1, PteFlags::R, 1)
            .unwrap();
        assert_eq!(set.append(incoming), Err(MapError::AlreadyMapped));
        assert_eq!(available(), before);
        assert!(set
            .table
            .translate(VirtAddr::new(0x2_0000_0000).unwrap().floor())
            .is_none());
        assert_eq!(
            set.user_bytes(0, start, data.len(), PteFlags::R).unwrap(),
            data
        );
        set.remove_user(0);
        assert!(set
            .table
            .translate(VirtAddr::new(start).unwrap().floor())
            .is_none());
    }
    assert_eq!(available(), baseline);
    info!("地址空间自检通过：Framed 映射、跨页拷贝、RAII 整体回收均正确");
    info!("MapArea unaligned copy/overlap/rollback/drop PASS");
}
