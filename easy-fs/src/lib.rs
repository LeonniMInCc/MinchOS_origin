#![no_std]
extern crate alloc;
#[cfg(test)]
extern crate std;
mod filesystem;
#[cfg(test)]
mod fs_tests;
#[cfg(test)]
mod tests;
pub use filesystem::*;

use alloc::{collections::VecDeque, sync::Arc};
use core::{
    any::Any,
    cell::UnsafeCell,
    ops::{Deref, DerefMut},
    sync::atomic::{AtomicBool, Ordering},
};
/// Non-reentrant spin lock. Callers must not yield or enable interrupts while held.
pub struct Mutex<T> {
    held: AtomicBool,
    value: UnsafeCell<T>,
}
// SAFETY: Moving Mutex transfers its T; T: Send permits that transfer and no guard can outlive its borrowed mutex.
unsafe impl<T: Send> Send for Mutex<T> {}
// SAFETY: Acquire/Release held flag admits only one Guard; T: Send allows ownership to pass between lock holders.
unsafe impl<T: Send> Sync for Mutex<T> {}
impl<T> Mutex<T> {
    pub const fn new(value: T) -> Self {
        Self {
            held: AtomicBool::new(false),
            value: UnsafeCell::new(value),
        }
    }
    pub fn lock(&self) -> Guard<'_, T> {
        while self
            .held
            .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            core::hint::spin_loop();
        }
        Guard(self, core::marker::PhantomData)
    }
}
/// A held guard must not make a `Send + !Sync` value shareable.
/// ```compile_fail
/// use easy_fs::Mutex;
/// use std::cell::Cell;
/// let lock = Mutex::new(Cell::new(0u32));
/// let guard = lock.lock();
/// std::thread::scope(|s| { s.spawn(|| guard.set(1)); });
/// ```
pub struct Guard<'a, T>(&'a Mutex<T>, core::marker::PhantomData<&'a mut T>);
impl<T> Deref for Guard<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        // SAFETY: This live Guard holds the lock until Drop; shared borrowing of the guard yields only shared access to T.
        unsafe { &*self.0.value.get() }
    }
}
impl<T> DerefMut for Guard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        // SAFETY: The live Guard exclusively holds the lock, and &mut self excludes other guard borrows until this reference ends.
        unsafe { &mut *self.0.value.get() }
    }
}
impl<T> Drop for Guard<'_, T> {
    fn drop(&mut self) {
        self.0.held.store(false, Ordering::Release);
    }
}
pub const BLOCK_SZ: usize = 512;
pub const CACHE_LIMIT: usize = 16;
pub trait BlockDevice: Send + Sync + Any {
    fn read_block(&self, block_id: usize, buf: &mut [u8]);
    fn write_block(&self, block_id: usize, buf: &[u8]);
}
pub struct BlockCache {
    data: [u8; BLOCK_SZ],
    id: usize,
    device: Arc<dyn BlockDevice>,
    dirty: bool,
}
/// Explicit little-endian codecs: never reinterpret arbitrary disk bytes as Rust references.
pub trait DiskValue: Sized {
    const SIZE: usize;
    const ALIGN: usize;
    fn decode(b: &[u8]) -> Self;
    fn encode(self, b: &mut [u8]);
}
macro_rules! disk_int { ($($t:ty),*) => { $(impl DiskValue for $t { const SIZE:usize=core::mem::size_of::<Self>(); const ALIGN:usize=core::mem::align_of::<Self>(); fn decode(b:&[u8])->Self { Self::from_le_bytes(b.try_into().unwrap()) } fn encode(self,b:&mut[u8]) { b.copy_from_slice(&self.to_le_bytes()); } })* }; }
disk_int!(u8, u16, u32, u64);
impl BlockCache {
    fn range<T: DiskValue>(offset: usize) -> Result<core::ops::Range<usize>, CacheError> {
        let end = offset
            .checked_add(T::SIZE)
            .filter(|e| *e <= BLOCK_SZ)
            .ok_or(CacheError::Bounds)?;
        if !offset.is_multiple_of(T::ALIGN) {
            return Err(CacheError::Alignment);
        }
        Ok(offset..end)
    }
    pub fn read<T: DiskValue, R>(
        &self,
        offset: usize,
        f: impl FnOnce(T) -> R,
    ) -> Result<R, CacheError> {
        Ok(f(T::decode(&self.data[Self::range::<T>(offset)?])))
    }
    pub fn modify<T: DiskValue, R>(
        &mut self,
        offset: usize,
        f: impl FnOnce(&mut T) -> R,
    ) -> Result<R, CacheError> {
        let range = Self::range::<T>(offset)?;
        let mut value = T::decode(&self.data[range.clone()]);
        let r = f(&mut value);
        value.encode(&mut self.data[range]);
        self.dirty = true;
        Ok(r)
    }
    fn new(id: usize, device: Arc<dyn BlockDevice>) -> Self {
        let mut data = [0; BLOCK_SZ];
        device.read_block(id, &mut data);
        Self {
            data,
            id,
            device,
            dirty: false,
        }
    }
    pub fn sync(&mut self) {
        if self.dirty {
            self.device.write_block(self.id, &self.data);
            self.dirty = false;
        }
    }
}
impl Drop for BlockCache {
    fn drop(&mut self) {
        self.sync();
    }
}
#[derive(Default, Copy, Clone, Debug)]
pub struct CacheStats {
    pub hits: usize,
    pub misses: usize,
    pub evictions: usize,
}
#[derive(Debug, PartialEq, Eq)]
pub enum CacheError {
    AllPinned,
    Bounds,
    Alignment,
    InvalidSuperblock,
    DoubleFree,
}
type Entry = Arc<Mutex<BlockCache>>;
pub struct CacheManager {
    queue: VecDeque<(usize, usize, Entry)>,
    stats: CacheStats,
}
impl Default for CacheManager {
    fn default() -> Self {
        Self::new()
    }
}
impl CacheManager {
    pub const fn new() -> Self {
        Self {
            queue: VecDeque::new(),
            stats: CacheStats {
                hits: 0,
                misses: 0,
                evictions: 0,
            },
        }
    }
    pub fn get(&mut self, id: usize, device: Arc<dyn BlockDevice>) -> Result<Entry, CacheError> {
        let key = Arc::as_ptr(&device) as *const () as usize;
        if let Some(i) = self
            .queue
            .iter()
            .position(|(d, b, _)| *d == key && *b == id)
        {
            self.stats.hits += 1;
            let item = self.queue.remove(i).unwrap();
            let result = item.2.clone();
            self.queue.push_back(item);
            return Ok(result);
        }
        if self.queue.len() == CACHE_LIMIT {
            let i = self
                .queue
                .iter()
                .position(|(_, _, c)| Arc::strong_count(c) == 1)
                .ok_or(CacheError::AllPinned)?;
            self.queue.remove(i);
            self.stats.evictions += 1;
        }
        self.stats.misses += 1;
        let c = Arc::new(Mutex::new(BlockCache::new(id, device)));
        self.queue.push_back((key, id, c.clone()));
        Ok(c)
    }
    pub fn sync_all(&self) {
        for (_, _, c) in &self.queue {
            c.lock().sync();
        }
    }
    pub fn stats(&self) -> CacheStats {
        self.stats
    }
}
static MANAGER: Mutex<CacheManager> = Mutex::new(CacheManager::new());
pub fn get_block_cache(id: usize, d: Arc<dyn BlockDevice>) -> Entry {
    MANAGER.lock().get(id, d).expect("all block caches pinned")
}
pub fn sync_all_blocks() {
    MANAGER.lock().sync_all();
}
pub fn block_cache_stats() -> CacheStats {
    MANAGER.lock().stats()
}

pub const EFS_MAGIC: u32 = 0x4343_4e55;
pub struct Bitmap {
    start: usize,
    blocks: usize,
}
impl Bitmap {
    pub fn new(start: usize, blocks: usize) -> Self {
        assert!(start.checked_add(blocks).is_some() && blocks.checked_mul(4096).is_some());
        Self { start, blocks }
    }
    pub fn alloc(&self, m: &mut CacheManager, d: Arc<dyn BlockDevice>) -> Option<usize> {
        for block in 0..self.blocks {
            let c = m.get(self.start + block, d.clone()).ok()?;
            let mut c = c.lock();
            for word in 0..64 {
                let v = c.read(word * 8, |v: u64| v).unwrap();
                if v != u64::MAX {
                    let bit = v.trailing_ones() as usize;
                    c.modify(word * 8, |v: &mut u64| *v |= 1 << bit).unwrap();
                    return Some(block * 4096 + word * 64 + bit);
                }
            }
        }
        None
    }
    pub fn dealloc(
        &self,
        m: &mut CacheManager,
        d: Arc<dyn BlockDevice>,
        bit: usize,
    ) -> Result<(), CacheError> {
        if bit >= self.blocks * 4096 {
            return Err(CacheError::Bounds);
        }
        let c = m.get(self.start + bit / 4096, d)?;
        let mut c = c.lock();
        let offset = (bit % 4096 / 64) * 8;
        let mask = 1u64 << (bit % 64);
        if c.read(offset, |v: u64| v & mask == 0)? {
            return Err(CacheError::DoubleFree);
        }
        c.modify(offset, |v: &mut u64| *v &= !mask)
    }
}
/// Six little-endian u32 fields, compatible with the course disk superblock.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct SuperBlock {
    pub magic: u32,
    pub total_blocks: u32,
    pub inode_bitmap_blocks: u32,
    pub inode_area_blocks: u32,
    pub data_bitmap_blocks: u32,
    pub data_area_blocks: u32,
}
impl SuperBlock {
    pub fn data_area_start(&self) -> u32 {
        1 + self.inode_bitmap_blocks + self.inode_area_blocks + self.data_bitmap_blocks
    }
    pub fn validate(&self, capacity: usize) -> Result<(), CacheError> {
        let fields = [
            self.inode_bitmap_blocks,
            self.inode_area_blocks,
            self.data_bitmap_blocks,
            self.data_area_blocks,
        ];
        let sum = fields.iter().try_fold(1u32, |a, b| a.checked_add(*b));
        if self.magic != EFS_MAGIC
            || fields.contains(&0)
            || sum != Some(self.total_blocks)
            || self.total_blocks as usize > capacity
            || u64::from(self.data_bitmap_blocks) * 4096 < u64::from(self.data_area_blocks)
            || u64::from(self.inode_bitmap_blocks) * 4096 < u64::from(self.inode_area_blocks) * 4
        {
            return Err(CacheError::InvalidSuperblock);
        }
        Ok(())
    }
}
impl DiskValue for SuperBlock {
    const SIZE: usize = 24;
    const ALIGN: usize = 4;
    fn decode(b: &[u8]) -> Self {
        let mut v = [0; 6];
        for (x, c) in v.iter_mut().zip(b.as_chunks::<4>().0) {
            *x = u32::from_le_bytes(*c);
        }
        Self {
            magic: v[0],
            total_blocks: v[1],
            inode_bitmap_blocks: v[2],
            inode_area_blocks: v[3],
            data_bitmap_blocks: v[4],
            data_area_blocks: v[5],
        }
    }
    fn encode(self, b: &mut [u8]) {
        for (v, c) in [
            self.magic,
            self.total_blocks,
            self.inode_bitmap_blocks,
            self.inode_area_blocks,
            self.data_bitmap_blocks,
            self.data_area_blocks,
        ]
        .iter()
        .zip(b.as_chunks_mut::<4>().0)
        {
            c.copy_from_slice(&v.to_le_bytes());
        }
    }
}
pub fn mount(d: &dyn BlockDevice, capacity: usize) -> Result<SuperBlock, CacheError> {
    let mut b = [0; BLOCK_SZ];
    d.read_block(0, &mut b);
    let sb = SuperBlock::decode(&b[..24]);
    sb.validate(capacity)?;
    Ok(sb)
}
/// Explicit destructive formatter, only called by the host tool with create_new.
pub fn format_device(d: &dyn BlockDevice, total: u32) -> Result<SuperBlock, CacheError> {
    let remaining = total.checked_sub(34).ok_or(CacheError::InvalidSuperblock)?;
    let bitmap = remaining.div_ceil(4097);
    let sb = SuperBlock {
        magic: EFS_MAGIC,
        total_blocks: total,
        inode_bitmap_blocks: 1,
        inode_area_blocks: 32,
        data_bitmap_blocks: bitmap,
        data_area_blocks: remaining - bitmap,
    };
    sb.validate(total as usize)?;
    for i in 0..total {
        d.write_block(i as usize, &[0; BLOCK_SZ]);
    }
    let mut b = [0; BLOCK_SZ];
    sb.encode(&mut b[..24]);
    d.write_block(0, &b);
    Ok(sb)
}
