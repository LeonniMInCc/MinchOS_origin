//! Open file descriptions own offsets; Arc sharing gives fork/dup semantics.
use super::File;
use crate::{mm::UserBuffer, sync::UPSafeCell};
use alloc::{string::String, sync::Arc, vec::Vec};
use easy_fs::{EasyFileSystem, Inode, Mutex, MAX_FILE_SIZE};
pub const WRONLY: u32 = 1;
pub const CREATE: u32 = 512;
pub const TRUNC: u32 = 1024;
pub struct OSInode {
    readable: bool,
    writable: bool,
    inner: UPSafeCell<(usize, Arc<Inode>)>,
}
impl File for OSInode {
    fn readable(&self) -> bool {
        self.readable
    }
    fn writable(&self) -> bool {
        self.writable
    }
    fn read(&self, mut buf: UserBuffer) -> Option<usize> {
        let mut inner = self.inner.exclusive_access();
        let count = buf.len().min(inner.1.size().ok()?.saturating_sub(inner.0));
        let mut data = alloc::vec![0;count];
        let n = inner.1.read_at(inner.0, &mut data).ok()?;
        inner.0 += n;
        for (slot, b) in buf.bytes_mut().zip(data.into_iter().take(n)) {
            *slot = b;
        }
        Some(n)
    }
    fn write(&self, buf: UserBuffer) -> Option<usize> {
        if buf.len() > MAX_FILE_SIZE {
            return None;
        }
        let data: Vec<_> = buf.bytes().collect();
        let mut inner = self.inner.exclusive_access();
        let n = inner.1.write_at(inner.0, &data).ok()?;
        inner.0 += n;
        Some(n)
    }
    fn seek(&self, offset: isize, whence: usize) -> Option<usize> {
        let mut inner = self.inner.exclusive_access();
        let base = match whence {
            0 => 0,
            1 => inner.0,
            2 => inner.1.size().ok()?,
            _ => return None,
        };
        let pos = base
            .checked_add_signed(offset)
            .filter(|p| *p <= MAX_FILE_SIZE)?;
        inner.0 = pos;
        Some(pos)
    }
}
static FILESYSTEM: UPSafeCell<Option<Arc<Mutex<EasyFileSystem>>>> =
    // SAFETY: FILESYSTEM is accessed on one hart with SIE=0; RefMut is dropped before I/O or scheduling.
    unsafe { UPSafeCell::new(None) };
fn fs() -> Option<Arc<Mutex<EasyFileSystem>>> {
    FILESYSTEM.exclusive_access().clone()
}
fn root() -> Option<Inode> {
    Some(EasyFileSystem::root_inode(&fs()?))
}
pub fn init() -> bool {
    let Some((device, capacity)) = crate::block::device() else {
        return false;
    };
    let Ok(fs) = EasyFileSystem::open(device, capacity) else {
        error!("文件系统挂载失败");
        return false;
    };
    let root = EasyFileSystem::root_inode(&fs);
    let Ok(names) = root.ls() else { return false };
    info!("文件系统已挂载：根目录 {} 个文件", names.len());
    *FILESYSTEM.exclusive_access() = Some(fs);
    let count = (|| {
        let r = root
            .find("bootcount")
            .ok()?
            .map(Ok)
            .unwrap_or_else(|| root.create("bootcount"))
            .ok()?;
        let mut bytes = [0; 8];
        let n = r.read_at(0, &mut bytes).ok()?;
        if n != 0 && n != 8 {
            return None;
        }
        let count = u64::from_le_bytes(bytes).checked_add(1)?;
        r.write_at(0, &count.to_le_bytes()).ok()?;
        Some(count)
    })();
    sync();
    if let Some(n) = count {
        info!("持久化自检：这是第 {} 次启动 —— bootcount 文件已同步", n);
    } else {
        error!("bootcount 损坏或磁盘已满");
        return false;
    }
    true
}
pub fn open_file(name: &str, flags: u32) -> Option<Arc<OSInode>> {
    if flags & !(3 | CREATE | TRUNC) != 0 || flags & 3 == 3 {
        return None;
    }
    let writable = flags & 3 != 0;
    let readable = flags & 3 != WRONLY;
    if !writable && flags & (CREATE | TRUNC) != 0 {
        return None;
    }
    let root = root()?;
    let inode = match root.find(name).ok()? {
        Some(i) => i,
        None if flags & CREATE != 0 => root.create(name).ok()?,
        _ => return None,
    };
    if flags & TRUNC != 0 {
        inode.clear().ok()?;
    }
    Some(Arc::new(OSInode {
        readable,
        writable,
        // SAFETY: OSInode offset/inode borrows stay within non-preemptible kernel calls; no RefMut crosses schedule.
        inner: unsafe { UPSafeCell::new((0, inode)) },
    }))
}
pub fn read_file(name: &str) -> Option<Vec<u8>> {
    let i = root()?.find(name).ok()??;
    let mut bytes = alloc::vec![0;i.size().ok()?];
    let n = i.read_at(0, &mut bytes).ok()?;
    if n != bytes.len() {
        return None;
    }
    Some(bytes)
}
pub fn list_files() -> Option<Vec<String>> {
    root()?.ls().ok()
}
pub fn sync() {
    if let Some(fs) = fs() {
        fs.lock().sync();
    }
}
pub fn clear_cache() {
    if let Some(fs) = fs() {
        let mut f = fs.lock();
        info!("filesystem block_cache_stats={:?}", f.stats());
        f.clear_cache();
    }
}
pub fn unlink(name: &str) -> bool {
    root().is_some_and(|r| r.unlink(name).is_ok())
}
