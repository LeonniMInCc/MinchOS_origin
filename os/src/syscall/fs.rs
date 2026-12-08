//! Validate descriptor direction and the complete user range BEFORE any I/O.
use crate::{fs::UserBuffer, task::fd_to_file};
pub fn sys_read(fd: usize, address: usize, len: usize) -> isize {
    let Some(file) = fd_to_file(fd).filter(|f| f.readable()) else {
        return -1;
    };
    let Some(buf) = UserBuffer::new(address, len, true) else {
        return -1;
    };
    file.read(buf).map(|n| n as isize).unwrap_or(-1)
}
pub fn sys_write(fd: usize, ptr: *const u8, len: usize) -> isize {
    let Some(file) = fd_to_file(fd).filter(|f| f.writable()) else {
        return -1;
    };
    let Some(buf) = UserBuffer::new(ptr as usize, len, false) else {
        return -1;
    };
    file.write(buf).map(|n| n as isize).unwrap_or(-1)
}
