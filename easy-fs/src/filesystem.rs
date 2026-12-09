//! Checked little-endian flat filesystem. No disk bytes become Rust references.
use crate::*;
use alloc::{collections::BTreeMap, string::String, sync::Weak, vec::Vec};
pub const DIRECT_COUNT: usize = 27;
pub const MAX_FILE_SIZE: usize = (DIRECT_COUNT + 128) * BLOCK_SZ;
pub const DIRENT_SZ: usize = 32;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FsError {
    Corrupt,
    InvalidName,
    NoSpace,
    TooLarge,
    Exists,
    NotDirectory,
    Cache,
}
impl From<CacheError> for FsError {
    fn from(_: CacheError) -> Self {
        Self::Cache
    }
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct DiskInode {
    pub size: u32,
    pub direct: [u32; 27],
    pub indirect1: u32,
    reserved: [u32; 2],
    kind: u32,
}
const _: () = assert!(core::mem::size_of::<DiskInode>() == 128);
impl DiskInode {
    fn new(kind: u32) -> Self {
        Self {
            size: 0,
            direct: [0; 27],
            indirect1: 0,
            reserved: [0; 2],
            kind,
        }
    }
}
impl DiskValue for DiskInode {
    const SIZE: usize = 128;
    const ALIGN: usize = 4;
    fn decode(b: &[u8]) -> Self {
        let mut v = [0u32; 32];
        for (i, c) in b.as_chunks::<4>().0.iter().enumerate() {
            v[i] = u32::from_le_bytes(*c);
        }
        let mut direct = [0; 27];
        direct.copy_from_slice(&v[1..28]);
        Self {
            size: v[0],
            direct,
            indirect1: v[28],
            reserved: [v[29], v[30]],
            kind: v[31],
        }
    }
    fn encode(self, b: &mut [u8]) {
        let mut v = [0; 32];
        v[0] = self.size;
        v[1..28].copy_from_slice(&self.direct);
        v[28] = self.indirect1;
        v[29..31].copy_from_slice(&self.reserved);
        v[31] = self.kind;
        for (x, c) in v.iter().zip(b.as_chunks_mut::<4>().0.iter_mut()) {
            c.copy_from_slice(&x.to_le_bytes());
        }
    }
}
#[repr(C)]
pub struct DirEntry {
    pub name: [u8; 28],
    pub inode_id: u32,
}
const _: () = assert!(core::mem::size_of::<DirEntry>() == 32);
fn valid_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() < 28
        && s != "."
        && s != ".."
        && !s
            .bytes()
            .any(|b| b == 0 || b == b'/' || b == b'\n' || b == b'\r')
}
pub struct EasyFileSystem {
    device: Arc<dyn BlockDevice>,
    sb: SuperBlock,
    cache: CacheManager,
    handles: BTreeMap<u32, Weak<Inode>>,
    orphans: Vec<u32>,
}
impl EasyFileSystem {
    pub fn format(device: Arc<dyn BlockDevice>, total: u32) -> Result<Arc<Mutex<Self>>, FsError> {
        let sb = format_device(device.as_ref(), total).map_err(|_| FsError::Corrupt)?;
        let mut fs = Self {
            device,
            sb,
            cache: CacheManager::new(),
            handles: BTreeMap::new(),
            orphans: Vec::new(),
        };
        fs.set_bit(1, 0, true)?;
        fs.put_inode(0, DiskInode::new(2))?;
        fs.sync();
        Ok(Arc::new(Mutex::new(fs)))
    }
    pub fn open(
        device: Arc<dyn BlockDevice>,
        capacity: usize,
    ) -> Result<Arc<Mutex<Self>>, FsError> {
        let sb = mount(device.as_ref(), capacity).map_err(|_| FsError::Corrupt)?;
        let mut fs = Self {
            device,
            sb,
            cache: CacheManager::new(),
            handles: BTreeMap::new(),
            orphans: Vec::new(),
        };
        let root = fs.inode(0)?;
        if root.kind != 2 || !(root.size as usize).is_multiple_of(DIRENT_SZ) {
            return Err(FsError::Corrupt);
        }
        fs.entries(&root)?;
        Ok(Arc::new(Mutex::new(fs)))
    }
    pub fn root_inode(fs: &Arc<Mutex<Self>>) -> Inode {
        Inode {
            id: 0,
            fs: fs.clone(),
        }
    }
    pub fn sync(&mut self) {
        self.cache.sync_all();
    }
    pub fn stats(&self) -> CacheStats {
        self.cache.stats()
    }
    pub fn clear_cache(&mut self) {
        self.sync();
        self.cache = CacheManager::new();
        if self.orphans.is_empty() {
            self.orphans = Vec::new();
        }
    }
    fn block(&mut self, id: u32) -> Result<Entry, FsError> {
        if id >= self.sb.total_blocks {
            return Err(FsError::Corrupt);
        }
        Ok(self.cache.get(id as usize, self.device.clone())?)
    }
    fn bitmap_start(&self) -> u32 {
        1 + self.sb.inode_bitmap_blocks + self.sb.inode_area_blocks
    }
    fn bit(&mut self, start: u32, n: usize) -> Result<bool, FsError> {
        Ok(self
            .block(start + (n / 4096) as u32)?
            .lock()
            .read((n % 4096) / 64 * 8, |v: u64| v & (1u64 << (n % 64)) != 0)?)
    }
    fn set_bit(&mut self, start: u32, n: usize, on: bool) -> Result<(), FsError> {
        self.block(start + (n / 4096) as u32)?.lock().modify(
            (n % 4096) / 64 * 8,
            |v: &mut u64| {
                if on {
                    *v |= 1u64 << (n % 64)
                } else {
                    *v &= !(1u64 << (n % 64))
                }
            },
        )?;
        Ok(())
    }
    fn allocate(&mut self, start: u32, limit: usize) -> Result<usize, FsError> {
        for n in 0..limit {
            if !self.bit(start, n)? {
                self.set_bit(start, n, true)?;
                return Ok(n);
            }
        }
        Err(FsError::NoSpace)
    }
    fn alloc_data(&mut self) -> Result<u32, FsError> {
        let start = self.bitmap_start();
        let n = self.allocate(start, self.sb.data_area_blocks as usize)?;
        let b = self.sb.data_area_start() + n as u32;
        let c = self.block(b)?;
        let mut c = c.lock();
        c.data.fill(0);
        c.dirty = true;
        Ok(b)
    }
    fn free_data(&mut self, b: u32) -> Result<(), FsError> {
        self.check_data(b)?;
        let start = self.bitmap_start();
        self.set_bit(start, (b - self.sb.data_area_start()) as usize, false)
    }
    fn check_data(&mut self, b: u32) -> Result<(), FsError> {
        if b < self.sb.data_area_start() || b >= self.sb.total_blocks {
            return Err(FsError::Corrupt);
        }
        let start = self.bitmap_start();
        if !self.bit(start, (b - self.sb.data_area_start()) as usize)? {
            return Err(FsError::Corrupt);
        }
        Ok(())
    }
    fn inode_pos(&self, id: u32) -> Result<(u32, usize), FsError> {
        if id >= self.sb.inode_area_blocks * 4 {
            return Err(FsError::Corrupt);
        }
        Ok((
            1 + self.sb.inode_bitmap_blocks + id / 4,
            id as usize % 4 * 128,
        ))
    }
    fn inode(&mut self, id: u32) -> Result<DiskInode, FsError> {
        let (b, o) = self.inode_pos(id)?;
        if !self.bit(1, id as usize)? {
            return Err(FsError::Corrupt);
        }
        let inode = self.block(b)?.lock().read(o, |v: DiskInode| v)?;
        if inode.size as usize > MAX_FILE_SIZE || !(inode.kind == 1 || inode.kind == 2) {
            return Err(FsError::Corrupt);
        }
        self.blocks(&inode)?;
        Ok(inode)
    }
    fn put_inode(&mut self, id: u32, inode: DiskInode) -> Result<(), FsError> {
        let (b, o) = self.inode_pos(id)?;
        self.block(b)?
            .lock()
            .modify(o, |v: &mut DiskInode| *v = inode)?;
        Ok(())
    }
    fn blocks(&mut self, i: &DiskInode) -> Result<Vec<u32>, FsError> {
        let count = (i.size as usize).div_ceil(512);
        let mut out = Vec::with_capacity(count);
        if count > 27 {
            self.check_data(i.indirect1)?;
        }
        for n in 0..count {
            let b = if n < 27 {
                i.direct[n]
            } else {
                self.block(i.indirect1)?
                    .lock()
                    .read((n - 27) * 4, |v: u32| v)?
            };
            self.check_data(b)?;
            if out.contains(&b) || b == i.indirect1 {
                return Err(FsError::Corrupt);
            }
            out.push(b);
        }
        Ok(out)
    }
    fn read(&mut self, i: &DiskInode, offset: usize, out: &mut [u8]) -> Result<usize, FsError> {
        if offset >= i.size as usize {
            return Ok(0);
        }
        let count = out.len().min(i.size as usize - offset);
        let blocks = self.blocks(i)?;
        let mut done = 0;
        while done < count {
            let p = offset + done;
            let n = (512 - p % 512).min(count - done);
            out[done..done + n]
                .copy_from_slice(&self.block(blocks[p / 512])?.lock().data[p % 512..p % 512 + n]);
            done += n;
        }
        Ok(count)
    }
    fn write_existing(
        &mut self,
        blocks: &[u32],
        offset: usize,
        data: &[u8],
    ) -> Result<(), FsError> {
        let mut done = 0;
        while done < data.len() {
            let p = offset + done;
            let n = (512 - p % 512).min(data.len() - done);
            let c = self.block(blocks[p / 512])?;
            let mut c = c.lock();
            c.data[p % 512..p % 512 + n].copy_from_slice(&data[done..done + n]);
            c.dirty = true;
            done += n;
        }
        Ok(())
    }
    fn write(&mut self, id: u32, offset: usize, data: &[u8]) -> Result<usize, FsError> {
        let mut i = self.inode(id)?;
        if data.is_empty() {
            return Ok(0);
        }
        let end = offset
            .checked_add(data.len())
            .filter(|e| *e <= MAX_FILE_SIZE)
            .ok_or(FsError::TooLarge)?;
        let old_size = i.size as usize;
        let mut blocks = self.blocks(&i)?;
        let new_count = end.max(old_size).div_ceil(512);
        let need = new_count - blocks.len() + usize::from(new_count > 27 && i.indirect1 == 0);
        let mut allocated = Vec::with_capacity(need);
        for _ in 0..need {
            match self.alloc_data() {
                Ok(b) => allocated.push(b),
                Err(e) => {
                    for b in allocated {
                        self.free_data(b)?;
                    }
                    return Err(e);
                }
            }
        }
        // Commit only after every required allocation has succeeded. No pinned cache survives a call.
        let mut extra = allocated.into_iter();
        if new_count > 27 && i.indirect1 == 0 {
            i.indirect1 = extra.next().ok_or(FsError::Corrupt)?;
        }
        blocks.extend(extra);
        for (n, b) in blocks.iter().enumerate() {
            if n < 27 {
                i.direct[n] = *b
            } else {
                self.block(i.indirect1)?
                    .lock()
                    .modify((n - 27) * 4, |v: &mut u32| *v = *b)?;
            }
        }
        if offset > old_size {
            let zero = [0; 512];
            let mut p = old_size;
            while p < offset {
                let n = (offset - p).min(512);
                self.write_existing(&blocks, p, &zero[..n])?;
                p += n;
            }
        }
        self.write_existing(&blocks, offset, data)?;
        i.size = end.max(old_size) as u32;
        self.put_inode(id, i)?;
        Ok(data.len())
    }
    fn handle(&mut self, id: u32, owner: &Arc<Mutex<Self>>) -> Arc<Inode> {
        if let Some(i) = self.handles.get(&id).and_then(Weak::upgrade) {
            return i;
        }
        let i = Arc::new(Inode {
            id,
            fs: owner.clone(),
        });
        self.handles.insert(id, Arc::downgrade(&i));
        i
    }
    fn shrink(&mut self, id: u32, size: usize) -> Result<(), FsError> {
        let mut i = self.inode(id)?;
        if size > i.size as usize {
            return Err(FsError::TooLarge);
        }
        let mut blocks = self.blocks(&i)?;
        let keep = size.div_ceil(512);
        for b in blocks.drain(keep..) {
            self.free_data(b)?;
        }
        if keep <= 27 && i.indirect1 != 0 {
            self.free_data(i.indirect1)?;
            i.indirect1 = 0;
        }
        for n in keep..27 {
            i.direct[n] = 0;
        }
        if !size.is_multiple_of(512) {
            self.write_existing(&blocks, size, &[0; 512][..512 - size % 512])?;
        }
        i.size = size as u32;
        self.put_inode(id, i)
    }
    fn reclaim(&mut self, id: u32) -> Result<(), FsError> {
        self.clear(id)?;
        self.set_bit(1, id as usize, false)?;
        self.handles.remove(&id);
        Ok(())
    }
    fn clear(&mut self, id: u32) -> Result<(), FsError> {
        let mut i = self.inode(id)?;
        let blocks = self.blocks(&i)?;
        for b in blocks {
            self.free_data(b)?;
        }
        if i.indirect1 != 0 {
            self.free_data(i.indirect1)?;
        }
        i.size = 0;
        i.direct = [0; 27];
        i.indirect1 = 0;
        self.put_inode(id, i)
    }
    fn entries(&mut self, dir: &DiskInode) -> Result<Vec<(String, u32)>, FsError> {
        if dir.kind != 2 {
            return Err(FsError::NotDirectory);
        }
        if !(dir.size as usize).is_multiple_of(32) {
            return Err(FsError::Corrupt);
        }
        let mut entries = Vec::new();
        for n in 0..dir.size as usize / 32 {
            let mut b = [0; 32];
            if self.read(dir, n * 32, &mut b)? != 32 {
                return Err(FsError::Corrupt);
            }
            let len = b[..28]
                .iter()
                .position(|x| *x == 0)
                .ok_or(FsError::Corrupt)?;
            let name = core::str::from_utf8(&b[..len]).map_err(|_| FsError::Corrupt)?;
            if !valid_name(name) {
                return Err(FsError::Corrupt);
            }
            let id = u32::from_le_bytes(b[28..].try_into().unwrap());
            if id == 0 || entries.iter().any(|(s, _)| s == name) {
                return Err(FsError::Corrupt);
            }
            self.inode(id)?;
            entries.push((String::from(name), id));
        }
        Ok(entries)
    }
    pub fn usage(&mut self) -> Result<(usize, usize, usize), FsError> {
        let mut inode = 0;
        let mut data = 0;
        for n in 0..self.sb.inode_area_blocks as usize * 4 {
            inode += usize::from(self.bit(1, n)?);
        }
        let start = self.bitmap_start();
        for n in 0..self.sb.data_area_blocks as usize {
            data += usize::from(self.bit(start, n)?);
        }
        Ok((inode, data, self.sb.data_area_blocks as usize))
    }
}
pub struct Inode {
    id: u32,
    fs: Arc<Mutex<EasyFileSystem>>,
}
impl Inode {
    pub fn unlink(&self, name: &str) -> Result<(), FsError> {
        if !valid_name(name) {
            return Err(FsError::InvalidName);
        }
        let mut fs = self.fs.lock();
        let dir = fs.inode(self.id)?;
        let entries = fs.entries(&dir)?;
        let index = entries
            .iter()
            .position(|(s, _)| s == name)
            .ok_or(FsError::InvalidName)?;
        let id = entries[index].1;
        let (last_name, last_id) = entries.last().ok_or(FsError::Corrupt)?;
        let mut b = [0; 32];
        b[..last_name.len()].copy_from_slice(last_name.as_bytes());
        b[28..].copy_from_slice(&last_id.to_le_bytes());
        fs.write(self.id, index * 32, &b)?;
        fs.shrink(self.id, (entries.len() - 1) * 32)?;
        if fs.handles.get(&id).is_some_and(|w| w.strong_count() > 0) {
            fs.orphans.push(id);
        } else {
            fs.reclaim(id)?;
        }
        Ok(())
    }
    pub fn size(&self) -> Result<usize, FsError> {
        Ok(self.fs.lock().inode(self.id)?.size as usize)
    }
    pub fn read_at(&self, offset: usize, b: &mut [u8]) -> Result<usize, FsError> {
        let mut fs = self.fs.lock();
        let i = fs.inode(self.id)?;
        fs.read(&i, offset, b)
    }
    pub fn write_at(&self, offset: usize, b: &[u8]) -> Result<usize, FsError> {
        self.fs.lock().write(self.id, offset, b)
    }
    pub fn clear(&self) -> Result<(), FsError> {
        self.fs.lock().clear(self.id)
    }
    pub fn ls(&self) -> Result<Vec<String>, FsError> {
        let mut fs = self.fs.lock();
        let i = fs.inode(self.id)?;
        Ok(fs.entries(&i)?.into_iter().map(|(s, _)| s).collect())
    }
    pub fn find(&self, name: &str) -> Result<Option<Arc<Self>>, FsError> {
        if !valid_name(name) {
            return Err(FsError::InvalidName);
        }
        let mut fs = self.fs.lock();
        let i = fs.inode(self.id)?;
        Ok(fs
            .entries(&i)?
            .into_iter()
            .find(|(s, _)| s == name)
            .map(|(_, id)| fs.handle(id, &self.fs)))
    }
    pub fn create(&self, name: &str) -> Result<Arc<Self>, FsError> {
        if !valid_name(name) {
            return Err(FsError::InvalidName);
        }
        let mut fs = self.fs.lock();
        let i = fs.inode(self.id)?;
        if fs.entries(&i)?.iter().any(|(s, _)| s == name) {
            return Err(FsError::Exists);
        }
        let limit = fs.sb.inode_area_blocks as usize * 4;
        let id = fs.allocate(1, limit)? as u32;
        fs.put_inode(id, DiskInode::new(1))?;
        let mut entry = [0; 32];
        entry[..name.len()].copy_from_slice(name.as_bytes());
        entry[28..].copy_from_slice(&id.to_le_bytes());
        if let Err(e) = fs.write(self.id, i.size as usize, &entry) {
            fs.set_bit(1, id as usize, false)?;
            return Err(e);
        }
        Ok(fs.handle(id, &self.fs))
    }
}
impl Drop for Inode {
    fn drop(&mut self) {
        let mut fs = self.fs.lock();
        if let Some(pos) = fs.orphans.iter().position(|id| *id == self.id) {
            fs.orphans.swap_remove(pos);
            let _ = fs.reclaim(self.id);
        } else {
            fs.handles.remove(&self.id);
        }
    }
}
