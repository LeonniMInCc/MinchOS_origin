//! SV39 4 KiB mappings only. Owns table pages, never mapped data pages.
//! No satp writes; superpage leaves are rejected, never followed as pointers.
use super::address::*;
use super::frame_allocator::{frame_alloc, FrameTracker};
use alloc::vec::Vec;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PteFlags(u8);
impl PteFlags {
    pub const V: Self = Self(1);
    pub const R: Self = Self(2);
    pub const W: Self = Self(4);
    pub const X: Self = Self(8);
    pub const U: Self = Self(16);
    pub const G: Self = Self(32);
    pub const A: Self = Self(64);
    pub const D: Self = Self(128);
    pub fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }
    fn leaf(self) -> bool {
        self.0 & 14 != 0
    }
    fn legal_leaf(self) -> bool {
        self.leaf() && (!self.contains(Self::W) || self.contains(Self::R))
    }
}
impl core::ops::BitOr for PteFlags {
    type Output = Self;
    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageTableEntry(usize);
impl PageTableEntry {
    fn new(ppn: PhysPageNum, flags: PteFlags) -> Self {
        Self(ppn.value() << 10 | flags.0 as usize)
    }
    pub fn ppn(self) -> PhysPageNum {
        PhysPageNum::new((self.0 >> 10) & ((1usize << 44) - 1)).unwrap()
    }
    pub fn flags(self) -> PteFlags {
        PteFlags(self.0 as u8)
    }
    fn valid(self) -> bool {
        self.flags().contains(PteFlags::V) && self.0 >> 54 == 0
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MapError {
    OutOfMemory,
    InvalidFlags,
    InvalidRange,
    AlreadyMapped,
    NotMapped,
    InvalidDirectory,
}

pub struct PageTable {
    frames: Vec<FrameTracker>,
}
impl PageTable {
    pub fn new() -> Result<Self, MapError> {
        let frames = alloc::vec![frame_alloc().ok_or(MapError::OutOfMemory)?];
        Ok(Self { frames })
    }
    pub fn compact_metadata(&mut self) {
        self.frames.shrink_to_fit();
    }
    pub fn table_pages(&self) -> usize {
        self.frames.len()
    }
    pub fn token(&self) -> usize {
        8usize << 60 | self.frames[0].ppn().value()
    }
    fn read(&self, table: usize, index: usize) -> PageTableEntry {
        let bytes = &self.frames[table].bytes()[index * 8..index * 8 + 8];
        PageTableEntry(usize::from_le_bytes(bytes.try_into().unwrap()))
    }
    fn write(&mut self, table: usize, index: usize, pte: PageTableEntry) {
        self.frames[table].bytes_mut()[index * 8..index * 8 + 8]
            .copy_from_slice(&pte.0.to_le_bytes());
    }
    fn directory(&self, pte: PageTableEntry) -> Result<usize, MapError> {
        // U/A/D are reserved for non-leaf PTEs. RSW/G are permitted.
        if !pte.valid() || pte.flags().leaf() || pte.flags().0 & (16 | 64 | 128) != 0 {
            return Err(MapError::InvalidDirectory);
        }
        self.frames
            .iter()
            .position(|f| f.ppn() == pte.ppn())
            .ok_or(MapError::InvalidDirectory)
    }
    pub fn map(
        &mut self,
        vpn: VirtPageNum,
        ppn: PhysPageNum,
        flags: PteFlags,
    ) -> Result<(), MapError> {
        if !flags.legal_leaf() {
            return Err(MapError::InvalidFlags);
        }
        let indexes = vpn.indexes();
        let mut table = 0;
        for level in 0..2 {
            let pte = self.read(table, indexes[level]);
            if pte.0 == 0 {
                // Allocate every missing level before changing the tree. On failure,
                // temporary trackers drop, leaving mappings and ownership unchanged.
                let mut pending = Vec::new();
                for _ in level..2 {
                    pending.push(frame_alloc().ok_or(MapError::OutOfMemory)?);
                }
                for (depth, frame) in (level..2).zip(pending) {
                    let entry = PageTableEntry::new(frame.ppn(), PteFlags::V);
                    let next = self.frames.len();
                    self.frames.push(frame);
                    self.write(table, indexes[depth], entry);
                    table = next;
                }
                break;
            }
            table = self.directory(pte)?;
        }
        if self.read(table, indexes[2]).0 != 0 {
            return Err(MapError::AlreadyMapped);
        }
        self.write(
            table,
            indexes[2],
            PageTableEntry::new(ppn, flags | PteFlags::V),
        );
        Ok(())
    }
    fn leaf_slot(&self, vpn: VirtPageNum) -> Result<(usize, usize), MapError> {
        let indexes = vpn.indexes();
        let mut table = 0;
        for &index in &indexes[..2] {
            let pte = self.read(table, index);
            if pte.0 == 0 {
                return Err(MapError::NotMapped);
            }
            table = self.directory(pte)?;
        }
        Ok((table, indexes[2]))
    }
    pub fn translate(&self, vpn: VirtPageNum) -> Option<PageTableEntry> {
        let (table, index) = self.leaf_slot(vpn).ok()?;
        let pte = self.read(table, index);
        (pte.valid() && pte.flags().legal_leaf()).then_some(pte)
    }
    pub fn translate_va(&self, va: VirtAddr) -> Option<PhysAddr> {
        PhysAddr::new(self.translate(va.floor())?.ppn().addr().value() + (va.value() & 4095)).ok()
    }
    pub fn unmap(&mut self, vpn: VirtPageNum) -> Result<(), MapError> {
        let (table, index) = self.leaf_slot(vpn)?;
        if self.translate(vpn).is_none() {
            return Err(MapError::NotMapped);
        }
        self.write(table, index, PageTableEntry(0));
        // Empty directories remain owned until Drop; this is not a frame leak.
        Ok(())
    }
    pub fn reclaim_empty(&mut self) {
        loop {
            let empty = (1..self.frames.len())
                .rev()
                .find(|&i| self.frames[i].bytes().iter().all(|&b| b == 0));
            let Some(index) = empty else {
                break;
            };
            let ppn = self.frames[index].ppn();
            for t in 0..self.frames.len() {
                for slot in 0..512 {
                    let pte = self.read(t, slot);
                    if pte.valid() && !pte.flags().leaf() && pte.ppn() == ppn {
                        self.write(t, slot, PageTableEntry(0));
                    }
                }
            }
            self.frames.remove(index);
        }
    }
    pub fn dump(&self) {
        self.dump_level(0, 0, 0);
    }
    fn dump_level(&self, table: usize, depth: usize, prefix: usize) {
        for index in 0..512 {
            let pte = self.read(table, index);
            if pte.0 == 0 {
                continue;
            }
            let vpn = prefix | index << (9 * (2 - depth));
            let va = VirtPageNum::new(vpn).unwrap().addr().value();
            info!(
                "dump L{} index={} VA={:#x} PPN={:#x} flags={:#04x} {}",
                2 - depth,
                index,
                va,
                pte.ppn().value(),
                pte.flags().0,
                if pte.flags().leaf() {
                    "leaf"
                } else {
                    "directory"
                }
            );
            if depth < 2 && !pte.flags().leaf() {
                if let Ok(next) = self.directory(pte) {
                    self.dump_level(next, depth + 1, vpn);
                }
            }
        }
    }
}
