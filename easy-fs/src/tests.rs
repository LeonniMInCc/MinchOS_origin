use super::*;
use alloc::{sync::Arc, vec, vec::Vec};
use core::sync::atomic::{AtomicUsize, Ordering};
struct MemDisk {
    bytes: Mutex<Vec<[u8; 512]>>,
    reads: AtomicUsize,
    writes: AtomicUsize,
}
impl MemDisk {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            bytes: Mutex::new(vec![[0; 512]; 4096]),
            reads: AtomicUsize::new(0),
            writes: AtomicUsize::new(0),
        })
    }
}
impl BlockDevice for MemDisk {
    fn read_block(&self, id: usize, b: &mut [u8]) {
        b.copy_from_slice(&self.bytes.lock()[id]);
        self.reads.fetch_add(1, Ordering::Relaxed);
    }
    fn write_block(&self, id: usize, b: &[u8]) {
        self.bytes.lock()[id].copy_from_slice(b);
        self.writes.fetch_add(1, Ordering::Relaxed);
    }
}
#[test]
fn bitmap_reuses_freed_bit() {
    let d = MemDisk::new();
    let mut m = CacheManager::new();
    let b = Bitmap::new(1, 1);
    assert_eq!(b.alloc(&mut m, d.clone()), Some(0));
    b.dealloc(&mut m, d.clone(), 0).unwrap();
    assert_eq!(b.alloc(&mut m, d), Some(0));
}
#[test]
fn format_mount_layout() {
    let d = MemDisk::new();
    let sb = format_device(d.as_ref(), 4096).unwrap();
    assert_eq!(sb.data_area_start(), 35);
    assert_eq!(mount(d.as_ref(), 4096).unwrap(), sb);
}
#[test]
fn repeated_modifications_one_write() {
    let d = MemDisk::new();
    let mut m = CacheManager::new();
    let c = m.get(2, d.clone()).unwrap();
    for i in 0..20u32 {
        c.lock().modify(0, |v: &mut u32| *v = i).unwrap();
    }
    assert_eq!(d.writes.load(Ordering::Relaxed), 0);
    // Bypass the cache: a cache hit alone cannot prove durable bytes.
    assert_eq!(&d.bytes.lock()[2][..4], &0u32.to_le_bytes());
    assert_eq!(c.lock().read(0, |v: u32| v).unwrap(), 19);
    m.sync_all();
    assert_eq!(&d.bytes.lock()[2][..4], &19u32.to_le_bytes());
    assert_eq!(d.writes.load(Ordering::Relaxed), 1);
    m.sync_all();
    assert_eq!(d.writes.load(Ordering::Relaxed), 1);
    assert_eq!(&d.bytes.lock()[2][..4], &19u32.to_le_bytes());
}
#[test]
fn eviction_writes_dirty() {
    let d = MemDisk::new();
    let mut m = CacheManager::new();
    m.get(0, d.clone())
        .unwrap()
        .lock()
        .modify(0, |v: &mut u32| *v = 42)
        .unwrap();
    for i in 1..=16 {
        m.get(i, d.clone()).unwrap();
    }
    assert_eq!(d.writes.load(Ordering::Relaxed), 1);
    assert_eq!(m.stats().evictions, 1);
}
#[test]
fn pinned_is_not_evicted() {
    let d = MemDisk::new();
    let mut m = CacheManager::new();
    let held = m.get(0, d.clone()).unwrap();
    for i in 1..=20 {
        m.get(i, d.clone()).unwrap();
    }
    assert!(Arc::ptr_eq(&held, &m.get(0, d).unwrap()));
}
#[test]
fn all_pinned_returns_error() {
    let d = MemDisk::new();
    let mut m = CacheManager::new();
    let held: Vec<_> = (0..CACHE_LIMIT)
        .map(|i| m.get(i, d.clone()).unwrap())
        .collect();
    assert!(matches!(m.get(20, d), Err(CacheError::AllPinned)));
    assert_eq!(held.len(), 16);
}
#[test]
fn lru_refreshes_on_hit() {
    let d = MemDisk::new();
    let mut m = CacheManager::new();
    for i in 0..16 {
        m.get(i, d.clone()).unwrap();
    }
    m.get(0, d.clone()).unwrap();
    m.get(16, d.clone()).unwrap();
    let reads = d.reads.load(Ordering::Relaxed);
    m.get(0, d.clone()).unwrap();
    assert_eq!(d.reads.load(Ordering::Relaxed), reads);
    m.get(1, d.clone()).unwrap();
    assert_eq!(d.reads.load(Ordering::Relaxed), reads + 1);
}
#[test]
fn multiple_devices_same_block() {
    let a = MemDisk::new();
    let b = MemDisk::new();
    b.bytes.lock()[0][0] = 77;
    let mut m = CacheManager::new();
    assert_eq!(m.get(0, a).unwrap().lock().read(0, |v: u8| v).unwrap(), 0);
    assert_eq!(m.get(0, b).unwrap().lock().read(0, |v: u8| v).unwrap(), 77);
}
#[test]
fn dirty_drop_writes() {
    let d = MemDisk::new();
    {
        let mut m = CacheManager::new();
        m.get(0, d.clone())
            .unwrap()
            .lock()
            .modify(0, |v: &mut u64| *v = 12)
            .unwrap();
    }
    assert_eq!(d.writes.load(Ordering::Relaxed), 1);
}
#[test]
fn clean_drop_does_not_write() {
    let d = MemDisk::new();
    {
        let mut m = CacheManager::new();
        m.get(0, d.clone()).unwrap();
    }
    assert_eq!(d.writes.load(Ordering::Relaxed), 0);
}
#[test]
fn typed_alignment_refused() {
    let d = MemDisk::new();
    let mut m = CacheManager::new();
    assert_eq!(
        m.get(0, d).unwrap().lock().read(1, |v: u32| v),
        Err(CacheError::Alignment)
    );
}
#[test]
fn typed_bounds_refused() {
    let d = MemDisk::new();
    let mut m = CacheManager::new();
    assert_eq!(
        m.get(0, d).unwrap().lock().read(512, |v: u32| v),
        Err(CacheError::Bounds)
    );
}
#[test]
fn offset_overflow_refused() {
    let d = MemDisk::new();
    let mut m = CacheManager::new();
    assert_eq!(
        m.get(0, d).unwrap().lock().read(usize::MAX, |v: u64| v),
        Err(CacheError::Bounds)
    );
}
#[test]
fn typed_last_byte() {
    let d = MemDisk::new();
    let mut m = CacheManager::new();
    let c = m.get(0, d).unwrap();
    c.lock().modify(511, |v: &mut u8| *v = 55).unwrap();
    assert_eq!(c.lock().read(511, |v: u8| v).unwrap(), 55);
}
#[test]
fn malformed_superblock_read_only() {
    let d = MemDisk::new();
    assert_eq!(mount(d.as_ref(), 4096), Err(CacheError::InvalidSuperblock));
    assert_eq!(d.writes.load(Ordering::Relaxed), 0);
}
#[test]
fn superblock_capacity_refused() {
    let d = MemDisk::new();
    format_device(d.as_ref(), 4096).unwrap();
    assert_eq!(mount(d.as_ref(), 4095), Err(CacheError::InvalidSuperblock));
}
#[test]
fn superblock_overflow_refused() {
    let sb = SuperBlock {
        magic: EFS_MAGIC,
        total_blocks: 1,
        inode_bitmap_blocks: u32::MAX,
        inode_area_blocks: 32,
        data_bitmap_blocks: 1,
        data_area_blocks: 1,
    };
    assert_eq!(sb.validate(4096), Err(CacheError::InvalidSuperblock));
}
#[test]
fn bitmap_double_free_refused() {
    let d = MemDisk::new();
    let mut m = CacheManager::new();
    assert_eq!(
        Bitmap::new(1, 1).dealloc(&mut m, d, 0),
        Err(CacheError::DoubleFree)
    );
}
#[test]
fn bitmap_bounds_refused() {
    let d = MemDisk::new();
    let mut m = CacheManager::new();
    assert_eq!(
        Bitmap::new(1, 1).dealloc(&mut m, d, 4096),
        Err(CacheError::Bounds)
    );
}
#[test]
fn bitmap_full_returns_none() {
    let d = MemDisk::new();
    d.bytes.lock()[1] = [255; 512];
    assert_eq!(Bitmap::new(1, 1).alloc(&mut CacheManager::new(), d), None);
}
#[test]
fn too_small_format_no_writes() {
    let d = MemDisk::new();
    assert_eq!(
        format_device(d.as_ref(), 34),
        Err(CacheError::InvalidSuperblock)
    );
    assert_eq!(d.writes.load(Ordering::Relaxed), 0);
}
#[test]
fn hits_do_not_read_device() {
    let d = MemDisk::new();
    let mut m = CacheManager::new();
    m.get(0, d.clone()).unwrap();
    m.get(0, d.clone()).unwrap();
    assert_eq!(d.reads.load(Ordering::Relaxed), 1);
    assert_eq!(m.stats().hits, 1);
}
