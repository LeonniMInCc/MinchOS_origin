//! Chapter 12 image formatter (no files, inodes or FUSE mount yet).
use easy_fs::{format_device, mount, BlockDevice};
use std::{
    fs::{File, OpenOptions},
    os::unix::fs::FileExt,
};
struct FileDisk(File);
impl BlockDevice for FileDisk {
    fn read_block(&self, id: usize, buf: &mut [u8]) {
        assert_eq!(buf.len(), 512);
        self.0.read_exact_at(buf, id as u64 * 512).unwrap();
    }
    fn write_block(&self, id: usize, buf: &[u8]) {
        assert_eq!(buf.len(), 512);
        self.0.write_all_at(buf, id as u64 * 512).unwrap();
    }
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args_os()
        .nth(1)
        .ok_or("usage: easy-fs-fuse NEW_IMAGE (refuses existing files)")?;
    let disk = FileDisk(
        OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(path)?,
    );
    disk.0.set_len(4096 * 512)?;
    let sb = format_device(&disk, 4096).map_err(|e| format!("format: {e:?}"))?;
    disk.0.sync_all()?;
    assert_eq!(mount(&disk, 4096).unwrap(), sb);
    println!(
        "formatted and mounted: {sb:?}; data start={}",
        sb.data_area_start()
    );
    Ok(())
}
