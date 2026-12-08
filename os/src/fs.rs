//! Console files. Owned bounce buffers never retain a PCB borrow across scheduling.
use crate::{mm::page_table::PteFlags, task};
use alloc::{sync::Arc, vec, vec::Vec};

pub struct UserBuffer {
    address: usize,
    owner: usize,
    pub(crate) bytes: Vec<u8>,
    writable: bool,
}
impl UserBuffer {
    pub fn new(address: usize, len: usize, writable: bool) -> Option<Self> {
        let owner = task::current_task_id();
        let bytes = task::validate_buffer(
            address,
            len,
            if writable { PteFlags::W } else { PteFlags::R },
        )?;
        Some(Self {
            address,
            owner,
            bytes,
            writable,
        })
    }
    pub(crate) fn store(&self, bytes: &[u8]) -> Option<usize> {
        if !self.writable || bytes.len() > self.bytes.len() || self.owner != task::current_task_id()
        {
            return None;
        }
        task::write_buffer(self.address, bytes)?;
        Some(bytes.len())
    }
}
pub trait File: Send + Sync {
    fn readable(&self) -> bool;
    fn writable(&self) -> bool;
    fn read(&self, buf: UserBuffer) -> Option<usize>;
    fn write(&self, buf: UserBuffer) -> Option<usize>;
}
struct Stdin;
struct Stdout;
impl File for Stdin {
    fn readable(&self) -> bool {
        true
    }
    fn writable(&self) -> bool {
        false
    }
    fn write(&self, _buf: UserBuffer) -> Option<usize> {
        None
    }
    fn read(&self, buf: UserBuffer) -> Option<usize> {
        if buf.bytes.is_empty() {
            return Some(0);
        }
        let byte = loop {
            match crate::sbi::console_getchar() {
                Some(c) => break c,
                None => task::suspend_current_and_run_next(),
            }
        };
        // One-byte baseline; exercise compares a drain-to-capacity variant.
        buf.store(&[byte])
    }
}
impl File for Stdout {
    fn readable(&self) -> bool {
        false
    }
    fn writable(&self) -> bool {
        true
    }
    fn read(&self, _buf: UserBuffer) -> Option<usize> {
        None
    }
    fn write(&self, buf: UserBuffer) -> Option<usize> {
        for &b in &buf.bytes {
            crate::sbi::console_putchar(b as usize);
        }
        Some(buf.bytes.len())
    }
}
pub fn standard_files() -> Vec<Option<Arc<dyn File>>> {
    let output: Arc<dyn File> = Arc::new(Stdout);
    vec![
        Some(Arc::new(Stdin)),
        Some(Arc::clone(&output)),
        Some(output),
    ]
}
