//! 内存管理子系统。
//!
//! - 第 2 周：内核堆，供元数据使用。
//! - 第 6 周：页帧分配器 + 多级页表
//! - 第 7 周：地址空间抽象，开启 SV39 分页
//!
//! 注意区分两件事：本模块的**内核堆**管的是内核自己的小块内存（进程表、
//! 页表项数组这类元数据）；第 6 周的**页帧分配器**管的是整个物理内存的
//! 4 KiB 页，那是要分给用户进程用的。两者在地址空间里互不重叠。

mod address;
pub mod elf;
mod frame_allocator;
mod heap_allocator;
pub mod memory_set;
pub(crate) mod page_table;
mod selftest;

pub use heap_allocator::heap_test;

/// Heap metadata baseline after permanent frame bookkeeping is reserved.
static HEAP_BASELINE: crate::sync::UPSafeCell<usize> = unsafe { crate::sync::UPSafeCell::new(0) };

static FRAME_BASELINE: crate::sync::UPSafeCell<usize> = unsafe { crate::sync::UPSafeCell::new(0) };

pub fn usage() -> (usize, usize) {
    (frame_allocator::available(), heap_allocator::stats().0)
}

pub fn audit() {
    let before = *FRAME_BASELINE.exclusive_access();
    let after = frame_allocator::available();
    info!("process frame audit: before={} after={}", before, after);
    assert_eq!(before, after, "process frame leak");
    memory_set::compact_metadata();
    frame_allocator::audit(memory_set::live_table_pages());
    assert_eq!(
        heap_allocator::stats().0,
        *HEAP_BASELINE.exclusive_access(),
        "heap metadata leak"
    );
    info!("shutdown 页帧核对：堆元数据也与启动基线完全一致，无泄漏");
}

/// Initialize after BSS clearing: heap -> frames -> tables.
pub fn init() {
    heap_allocator::init();
    heap_test();
    frame_allocator::init();
    *HEAP_BASELINE.exclusive_access() = heap_allocator::stats().0;
    selftest::run();
    assert_eq!(
        heap_allocator::stats().0,
        *HEAP_BASELINE.exclusive_access(),
        "selftest heap leak"
    );
    memory_set::selftest();
    memory_set::init_kernel_space();
    memory_set::compact_metadata();
    *FRAME_BASELINE.exclusive_access() = frame_allocator::available();
    *HEAP_BASELINE.exclusive_access() = heap_allocator::stats().0;
    info!(
        "permanent kernel heap baseline={} after={} 无泄漏",
        *HEAP_BASELINE.exclusive_access(),
        heap_allocator::stats().0
    );
}
