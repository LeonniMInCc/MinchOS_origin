//! 内核可调参数。
//!
//! 散落各处的魔数很难维护，统一放这里。

/// 内核堆大小：3 MiB。
///
/// 够装下进程表、页表、文件描述符表这些元数据了。注意它是一个静态数组，
/// 整块落在 `.bss` 段里 —— 所以这个数字直接决定内核镜像加载后占多少物理内存。
pub const KERNEL_HEAP_SIZE: usize = 3 * 1024 * 1024;

/// 页大小：4 KiB。SV39 的基本单位。
pub const PAGE_SIZE: usize = 4096;

/// 页内偏移占的位数。`4096 = 2^12`，所以是 12。
pub const PAGE_SIZE_BITS: usize = 12;

/// 物理内存的终点。
///
/// QEMU virt 默认给 128 MiB 内存，起点 `0x80000000`，所以终点是 `0x88000000`。
/// `[ekernel, MEMORY_END)` 这一段就是可以分给用户进程的物理页。
pub const MEMORY_END: usize = 0x8800_0000;

// ---------------------------------------------------------------------------
// 虚拟地址布局（第 8 周起，每个进程一个地址空间）
// ---------------------------------------------------------------------------

/// 跳板页：整个 64 位虚拟地址空间的**最后一页**。
///
/// # 为什么需要它
///
/// 从第 8 周起，每个进程都有自己的地址空间，内核也有。trap 发生时
/// 必须从用户页表切到内核页表 —— 而 `csrw satp` 执行完之后，
/// **取下一条指令用的已经是新页表了**。
///
/// 所以执行切换的那段代码，必须在切换前后的两个地址空间里都存在，
/// 而且位于**完全相同的虚拟地址**。否则 `satp` 一换，PC 立刻指向
/// 一片没有映射的虚空 —— 而且此时连 trap 都处理不了，CPU 会直接卡死。
///
/// 解法就是：把这段代码单独放一页，在**每一个**地址空间里都映射到
/// 同一个虚拟地址上。这一页就叫"跳板"(trampoline)。
///
/// 选最高那一页是因为它离用户程序的地址范围最远，不会撞上。
pub const TRAMPOLINE: usize = usize::MAX - PAGE_SIZE + 1;

/// 每个进程的 [`crate::trap::TrapContext`] 在它自己地址空间里的位置：
/// 紧挨着跳板页下面。
///
/// 为什么要钉在固定虚拟地址？因为 `__alltraps` 需要一个地方存寄存器，
/// 而它运行时手上只有 `sscratch` 一个可用的值。把 TrapContext 固定在
/// 一个常量地址上，`sscratch` 就可以一直存它，省掉一层间接。
pub const TRAP_CONTEXT: usize = TRAMPOLINE - PAGE_SIZE;

/// 用户栈大小：8 KiB。
pub const USER_STACK_SIZE: usize = 4096 * 2;

/// 内核栈大小：32 KiB；保留 guard page。
/// 未优化 debug 下磁盘 exec → 文件系统 → 缓存/互斥的嵌套调用超过 8 KiB；
/// 首次 guard fault 由 GDB 捕获，不能靠 release 内联掩盖这个容量要求。
pub const KERNEL_STACK_SIZE: usize = 4096 * 8;

/// 同时存在的进程数上限。
///
/// 内核栈按 PID 从跳板页往下排，每个占 `KERNEL_STACK_SIZE + 一页 guard page`。
/// 进程太多会一路排进用户地址空间 —— [`crate::task::pid_alloc`] 在这里拦住。
pub const MAX_PROCESS_NUM: usize = 64;

/// PID 为 `pid` 的进程的内核栈在**内核地址空间**里的位置 `(低地址, 栈顶)`。
///
/// 从跳板页往下依次排布，每个栈之间留一页不映射的空隙 ——
/// 这就是 **guard page**：栈一旦写穿，立刻触发缺页异常，
/// 而不是悄悄改写隔壁任务的内核栈。
///
/// 内核栈溢出是最难查的一类 bug：症状会出现在另一个任务的数据上，
/// 现场和起因毫无关系。一页地址空间换一个"立刻崩在现场"，非常划算。
pub const fn kernel_stack_position(pid: usize) -> (usize, usize) {
    // 跳板页自己占一页，所以从 TRAMPOLINE 往下第一个栈也要先跳过它
    let top = TRAMPOLINE - PAGE_SIZE - pid * (KERNEL_STACK_SIZE + PAGE_SIZE);
    (top - KERNEL_STACK_SIZE, top)
}
