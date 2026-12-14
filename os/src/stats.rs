//! 调度与串口计数，单核且 SIE=0；不增加调度点。
use crate::sync::UPSafeCell;
// SAFETY: 所有访问都在不可抢占的单核内核。
static COUNTS: UPSafeCell<[usize; 8]> = unsafe { UPSafeCell::new([0; 8]) };
pub fn add(index: usize, n: usize) {
    let mut counts = COUNTS.exclusive_access();
    counts[index] = counts[index].saturating_add(n);
}
pub fn snapshot() -> [usize; 8] {
    *COUNTS.exclusive_access()
}
pub fn report() {
    let c = snapshot();
    info!("调度计数：yield={} preempt={} block={} wake={} idle_wfi={} external_claim={} rx={} dropped={}",
        c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7]);
}
pub fn sys_stats(ptr: usize) -> isize {
    let Some(buf) = crate::mm::page_table::translated_write_buffer(
        crate::task::current_user_token(),
        ptr,
        8 * core::mem::size_of::<usize>(),
    ) else {
        return -1;
    };
    let counts = snapshot();
    let mut buf = crate::mm::UserBuffer::new(buf);
    for (dst, byte) in buf
        .bytes_mut()
        .zip(counts.iter().flat_map(|n| n.to_ne_bytes()))
    {
        *dst = byte;
    }
    0
}
