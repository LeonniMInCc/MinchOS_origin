//! 内核可调参数。
//!
//! 散落各处的魔数很难维护，统一放这里。

/// 堆缩为 512 KiB，为固定从 0x80400000 开始的用户槽让出空间。
/// 链接脚本和启动断言共同保证内核（含静态栈）不侵入用户槽。
pub const KERNEL_HEAP_SIZE: usize = 512 * 1024;

/// 用户程序的加载地址。
///
/// 本章没有分页；第 i 个程序位于此地址 + i * APP_SIZE_LIMIT。
/// tools/build-user.py 为每个程序生成对应的定址链接脚本。
///
/// 第 7 周引入分页后，每个程序会有自己的地址空间，
/// 它们可以都"以为"自己在同一个虚拟地址上，而实际占用不同的物理页。
pub const APP_BASE_ADDRESS: usize = 0x8040_0000;

/// 单个用户程序的大小上限：128 KiB。
pub const APP_SIZE_LIMIT: usize = 0x2_0000;

/// 用户栈大小：8 KiB。
pub const USER_STACK_SIZE: usize = 4096 * 2;

/// 内核栈大小：8 KiB。用户程序陷入内核后，内核在这上面运行。
pub const KERNEL_STACK_SIZE: usize = 4096 * 2;

/// 最多能链接进内核的用户程序数量。
pub const MAX_APP_NUM: usize = 16;
