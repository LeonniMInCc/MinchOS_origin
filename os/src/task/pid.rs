//! PID and guarded kernel stack ownership. Recycle only when the PCB is dropped.
use crate::sync::UPSafeCell;
use alloc::vec::Vec;
struct Allocator {
    next: usize,
    free: Vec<usize>,
    live: usize,
}
static PIDS: UPSafeCell<Allocator> = unsafe {
    UPSafeCell::new(Allocator {
        next: 0,
        free: Vec::new(),
        live: 0,
    })
};
pub struct PidHandle(pub usize);
impl PidHandle {
    pub fn alloc() -> Self {
        let mut a = PIDS.exclusive_access();
        let id = a.free.pop().unwrap_or_else(|| {
            let n = a.next;
            a.next += 1;
            n
        });
        a.live += 1;
        Self(id)
    }
}
impl Drop for PidHandle {
    fn drop(&mut self) {
        let mut a = PIDS.exclusive_access();
        assert!(self.0 < a.next && !a.free.contains(&self.0));
        a.free.push(self.0);
        a.live -= 1;
    }
}
pub struct KernelStack {
    id: usize,
    pub top: usize,
}
impl KernelStack {
    pub fn new(pid: &PidHandle) -> Self {
        Self {
            id: pid.0,
            top: crate::mm::memory_set::alloc_kernel_stack(pid.0),
        }
    }
}
impl Drop for KernelStack {
    fn drop(&mut self) {
        let sp: usize;
        unsafe {
            core::arch::asm!("mv {}, sp", out(reg) sp, options(nostack));
        }
        let (bottom, top) = crate::config::kernel_stack_position(self.id);
        assert!(sp < bottom || sp >= top, "dropping active kernel stack");
        crate::mm::memory_set::free_kernel_stack(self.id);
    }
}
pub fn audit() {
    let mut a = PIDS.exclusive_access();
    assert_eq!(a.live, 0, "PID leak");
    assert_eq!(a.free.len(), a.next);
    a.free = Vec::new();
    info!("PID audit: live=0");
}
