//! Host-only formatter and read-only inspection. Existing images are never overwritten.
use easy_fs::{BlockDevice, EasyFileSystem};
use std::{
    fs::{File, OpenOptions},
    os::unix::fs::FileExt,
    path::Path,
    sync::Arc,
};
struct FileDisk(File);
impl BlockDevice for FileDisk {
    fn read_block(&self, id: usize, b: &mut [u8]) {
        self.0.read_exact_at(b, id as u64 * 512).unwrap();
    }
    fn write_block(&self, id: usize, b: &[u8]) {
        self.0.write_all_at(b, id as u64 * 512).unwrap();
    }
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().collect();
    if args.len() < 3 {
        return Err(
            "usage: easy-fs-fuse NEW_IMAGE ELF_DIRECTORY [BLOCKS] | --inspect IMAGE [NAME]".into(),
        );
    }
    if args[1] == "--inspect" {
        let d = Arc::new(FileDisk(OpenOptions::new().read(true).open(&args[2])?));
        let n = d.0.metadata()?.len() / 512;
        let fs = EasyFileSystem::open(d, n as usize).map_err(|e| format!("mount: {e:?}"))?;
        let root = EasyFileSystem::root_inode(&fs);
        if let Some(name) = args.get(3) {
            let f = root
                .find(name)
                .map_err(|e| format!("find:{e:?}"))?
                .ok_or("not found")?;
            let mut b = vec![0; f.size().map_err(|e| format!("size:{e:?}"))?];
            f.read_at(0, &mut b).map_err(|e| format!("read:{e:?}"))?;
            use std::io::Write;
            std::io::stdout().write_all(&b)?;
        } else {
            for s in root.ls().map_err(|e| format!("ls:{e:?}"))? {
                println!("{s}");
            }
        }
        return Ok(());
    }
    let total: u32 = args.get(3).map(|s| s.parse()).transpose()?.unwrap_or(4096);
    // Read and validate all inputs before creating the destination.
    let mut programs = Vec::new();
    for path in std::fs::read_dir(&args[2])? {
        let path = path?.path();
        if path.extension().is_some_and(|s| s == "elf") {
            let name = path
                .file_stem()
                .and_then(|s| s.to_str())
                .ok_or("invalid filename")?
                .to_string();
            if name.len() >= 28 {
                return Err("ELF name too long".into());
            }
            let bytes = std::fs::read(&path)?;
            if !bytes.starts_with(b"\x7fELF") || bytes.len() > easy_fs::MAX_FILE_SIZE {
                return Err("invalid/oversize ELF".into());
            }
            programs.push((name, bytes));
        }
    }
    programs.sort_by(|a, b| a.0.cmp(&b.0));
    if !programs.iter().any(|p| p.0 == "initproc") || !programs.iter().any(|p| p.0 == "user_shell")
    {
        return Err("missing initproc/user_shell ELF".into());
    }
    let path = Path::new(&args[1]);
    let d = Arc::new(FileDisk(
        OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(path)?,
    ));
    d.0.set_len(u64::from(total) * 512)?;
    let fs = EasyFileSystem::format(d.clone(), total).map_err(|e| format!("format:{e:?}"))?;
    let root = EasyFileSystem::root_inode(&fs);
    for (name, bytes) in &programs {
        let f = root
            .create(name)
            .map_err(|e| format!("create {name}: {e:?}"))?;
        f.write_at(0, bytes)
            .map_err(|e| format!("write {name}: {e:?}"))?;
    }
    fs.lock().sync();
    d.0.sync_all()?;
    println!(
        "formatted {}: {} real user ELFs, {} blocks",
        path.display(),
        programs.len(),
        total
    );
    Ok(())
}
