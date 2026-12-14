use super::*;
use alloc::{sync::Arc, vec, vec::Vec};
struct Disk(Mutex<Vec<[u8; 512]>>);
impl BlockDevice for Disk {
    fn read_block(&self, n: usize, b: &mut [u8]) {
        b.copy_from_slice(&self.0.lock()[n]);
    }
    fn write_block(&self, n: usize, b: &[u8]) {
        self.0.lock()[n].copy_from_slice(b);
    }
}
fn disk(n: usize) -> Arc<Disk> {
    Arc::new(Disk(Mutex::new(vec![[0; 512]; n])))
}
#[test]
fn filesystem_crosses_indirect_and_survives_remount() {
    let d = disk(1024);
    let fs = EasyFileSystem::format(d.clone(), 1024).unwrap();
    let root = EasyFileSystem::root_inode(&fs);
    let f = root.create("data").unwrap();
    let bytes: Vec<_> = (0..MAX_FILE_SIZE).map(|i| (i % 251) as u8).collect();
    assert_eq!(f.write_at(0, &bytes), Ok(bytes.len()));
    let mut out = vec![0; bytes.len()];
    assert_eq!(f.read_at(0, &mut out), Ok(out.len()));
    assert_eq!(bytes, out);
    assert_eq!(f.write_at(MAX_FILE_SIZE, &[1]), Err(FsError::TooLarge));
    fs.lock().sync();
    drop(f);
    drop(root);
    drop(fs);
    let fs = EasyFileSystem::open(d, 1024).unwrap();
    let f = EasyFileSystem::root_inode(&fs)
        .find("data")
        .unwrap()
        .unwrap();
    assert_eq!(f.read_at(0, &mut out), Ok(bytes.len()));
    assert_eq!(bytes, out);
}
#[test]
fn root_21_plus_one() {
    let fs = EasyFileSystem::format(disk(1024), 1024).unwrap();
    let r = EasyFileSystem::root_inode(&fs);
    for i in 0..22 {
        r.create(&alloc::format!("file{i}")).unwrap();
    }
    assert_eq!(r.ls().unwrap().len(), 22);
    for i in 0..22 {
        assert!(r.find(&alloc::format!("file{i}")).unwrap().is_some());
    }
}
#[test]
fn disk_full_growth_rolls_back() {
    let fs = EasyFileSystem::format(disk(40), 40).unwrap();
    let r = EasyFileSystem::root_inode(&fs);
    let f = r.create("a").unwrap();
    f.write_at(0, b"old").unwrap();
    let before = fs.lock().usage().unwrap();
    assert_eq!(f.write_at(0, &vec![7; 512 * 10]), Err(FsError::NoSpace));
    assert_eq!(fs.lock().usage().unwrap(), before);
    let mut b = [0; 3];
    assert_eq!(f.read_at(0, &mut b), Ok(3));
    assert_eq!(&b, b"old");
    assert_eq!(f.size(), Ok(3));
}
#[test]
fn holes_clear_and_reallocate_zero() {
    let fs = EasyFileSystem::format(disk(256), 256).unwrap();
    let r = EasyFileSystem::root_inode(&fs);
    let f = r.create("a").unwrap();
    f.write_at(0, &vec![9; 16000]).unwrap();
    f.clear().unwrap();
    f.write_at(1000, b"x").unwrap();
    let mut b = vec![99; 1001];
    f.read_at(0, &mut b).unwrap();
    assert_eq!(b[1000], b'x');
    assert!(b[..1000].iter().all(|x| *x == 0));
    f.clear().unwrap();
    assert_eq!(fs.lock().usage().unwrap().1, 1);
}
#[test]
fn invalid_names_and_corrupt_lengths_rejected() {
    let d = disk(256);
    let fs = EasyFileSystem::format(d.clone(), 256).unwrap();
    let r = EasyFileSystem::root_inode(&fs);
    for name in ["", "a/b", "..", ".", "a\0b", "abcdefghijklmnopqrstuvwxyzAB"] {
        assert!(r.create(name).is_err());
    }
    r.create("你好").unwrap();
    assert!(r.find("你好").unwrap().is_some());
    let mut guard = fs.lock();
    guard.sync();
    drop(guard);
    drop(r);
    drop(fs);
    d.0.lock()[2][..4].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(EasyFileSystem::open(d, 256).is_err());
}
#[test]
fn corrupt_directory_bytes_and_inode_pointers_are_rejected_without_writes() {
    for mode in 0..5 {
        let d = disk(256);
        let fs = EasyFileSystem::format(d.clone(), 256).unwrap();
        let r = EasyFileSystem::root_inode(&fs);
        let f = r.create("valid").unwrap();
        f.write_at(0, b"payload").unwrap();
        fs.lock().sync();
        drop(f);
        drop(r);
        drop(fs);
        {
            let mut b = d.0.lock();
            let sb = SuperBlock::decode(&b[0][..24]);
            let dir = sb.data_area_start() as usize;
            match mode {
                0 => b[dir][0] = 0xff,        // invalid UTF-8
                1 => b[dir][..28].fill(b'x'), // missing name terminator
                2 => b[dir][28..32].copy_from_slice(&u32::MAX.to_le_bytes()),
                3 => b[2][128 + 4..128 + 8].copy_from_slice(&u32::MAX.to_le_bytes()),
                _ => b[2][128..128 + 4].copy_from_slice(&u32::MAX.to_le_bytes()),
            }
        }
        let before = d.0.lock().clone();
        assert!(EasyFileSystem::open(d.clone(), 256).is_err());
        assert_eq!(*d.0.lock(), before);
    }
}
#[test]
fn inode_exhaustion_is_bounded_and_clear_reuses_all_data() {
    let fs = EasyFileSystem::format(disk(1024), 1024).unwrap();
    let r = EasyFileSystem::root_inode(&fs);
    for i in 0..127 {
        r.create(&alloc::format!("n{i}")).unwrap();
    }
    let before = fs.lock().usage().unwrap();
    assert!(matches!(r.create("full"), Err(FsError::NoSpace)));
    assert_eq!(fs.lock().usage().unwrap(), before);
    let a = r.find("n0").unwrap().unwrap();
    a.write_at(0, &vec![3; MAX_FILE_SIZE]).unwrap();
    a.clear().unwrap();
    assert_eq!(fs.lock().usage().unwrap(), before);
    assert_eq!(a.write_at(usize::MAX, b"x"), Err(FsError::TooLarge));
    assert_eq!(a.read_at(usize::MAX, &mut [0; 1]), Ok(0));
}
#[test]
fn unlink_defers_reclaim_until_last_open() {
    let fs = EasyFileSystem::format(disk(256), 256).unwrap();
    let r = EasyFileSystem::root_inode(&fs);
    let a = r.create("a").unwrap();
    a.write_at(0, b"old").unwrap();
    let other = r.find("a").unwrap().unwrap();
    let used = fs.lock().usage().unwrap();
    r.unlink("a").unwrap();
    assert!(r.find("a").unwrap().is_none());
    let fresh = r.create("a").unwrap();
    fresh.write_at(0, b"new").unwrap();
    let mut b = [0; 3];
    other.read_at(0, &mut b).unwrap();
    assert_eq!(&b, b"old");
    drop(a);
    assert_eq!(fs.lock().usage().unwrap().0, used.0 + 1);
    drop(other);
    assert_eq!(fs.lock().usage().unwrap().0, used.0);
    fresh.read_at(0, &mut b).unwrap();
    assert_eq!(&b, b"new");
}
