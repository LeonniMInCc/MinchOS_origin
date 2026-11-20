//! 用户程序装载。
//!
//! 第 7 周起改为解析 **ELF** 而不是拷贝裸字节。区别在于 ELF 告诉了我们
//! 两件之前只能靠假定的事：程序的入口在哪，以及哪一段是代码、哪一段是数据。
//!
//! # 内存布局
//!
//! ```text
//!   0x80200000  内核镜像（.text/.rodata/.data/.bss，含内核堆与内核栈）
//!   0x80800000  用户程序槽位  16 × 128 KiB
//!   0x80a00000  用户栈        16 × 8 KiB
//!   0x80a20000  空闲物理页帧
//! ```
//!
//! **用户栈从第 7 周起不再放在内核 `.bss` 里。** 开启分页后，
//! "用户能不能访问某一页"由页表项的 `U` 位决定，而内核 `.bss` 整体
//! 是不带 `U` 的 —— 用户栈混在里面就没法单独开权限。
//!
//! 内核栈仍然留在 `.bss`：它本来就只有内核能碰。

use crate::config::{
    app_base, app_region_end, user_stack_range, APP_BASE_ADDRESS, APP_SIZE_LIMIT,
    KERNEL_STACK_SIZE, MAX_APP_NUM, USER_STACK_BASE,
};
use crate::mm::elf::ElfFile;
use crate::trap::TrapContext;
use core::arch::asm;
use core::mem::size_of;

// ---------------------------------------------------------------------------
// 内核栈（每任务一个，留在内核 .bss 里）
// ---------------------------------------------------------------------------

#[repr(align(4096))]
struct KernelStack {
    #[allow(dead_code)] // 只取地址；实际读写由 CPU 通过 sp 完成
    data: [u8; KERNEL_STACK_SIZE],
}

static mut KERNEL_STACKS: [KernelStack; MAX_APP_NUM] = [const {
    KernelStack {
        data: [0; KERNEL_STACK_SIZE],
    }
}; MAX_APP_NUM];

fn kernel_stack_top(app_id: usize) -> usize {
    assert!(app_id < MAX_APP_NUM, "任务编号 {app_id} 越界");
    let base = (&raw const KERNEL_STACKS).cast::<KernelStack>();
    // SAFETY: 上面刚断言过 app_id 在数组范围内。
    unsafe { base.add(app_id) as usize + KERNEL_STACK_SIZE }
}

// ---------------------------------------------------------------------------
// 程序表
// ---------------------------------------------------------------------------

extern "C" {
    /// 由 `build.rs` 生成的 `link_app.S` 提供。
    static _num_app: usize;
}

fn app_table() -> *const usize {
    &raw const _num_app
}

/// 链接进内核的用户程序数量。
pub fn num_app() -> usize {
    // SAFETY: link_app.S 保证表头就是一个 usize 的计数。
    unsafe { app_table().read_volatile() }
}

/// 第 `app_id` 个程序的 ELF 字节。
fn app_elf_bytes(app_id: usize) -> &'static [u8] {
    assert!(app_id < num_app(), "程序编号 {app_id} 越界");
    // SAFETY: link_app.S 保证了表的布局；这些字节嵌在内核 .data 段里，
    // 生命周期和内核一样长。
    unsafe {
        let starts = app_table().add(1);
        let start = starts.add(app_id).read_volatile();
        let end = starts.add(app_id + 1).read_volatile();
        core::slice::from_raw_parts(start as *const u8, end - start)
    }
}

fn parse_app(app_id: usize) -> ElfFile<'static> {
    ElfFile::parse(app_elf_bytes(app_id))
        .unwrap_or_else(|e| panic!("程序 {app_id} 不是合法的 ELF：{e}"))
}

/// 第 `app_id` 个程序的入口地址。
///
/// 之前几章是直接假定"入口 = 加载地址"。这个假定碰巧成立（链接脚本
/// 把 `.text.entry` 放在最前面），但它是个假定 —— 现在从 ELF 头里读，
/// 就不再依赖链接脚本的内部细节了。
pub fn app_entry(app_id: usize) -> usize {
    parse_app(app_id).entry()
}

/// 把全部用户程序装入各自的槽位。开机时调用一次。
pub fn load_apps() {
    let n = num_app();
    assert!(n <= MAX_APP_NUM, "用户程序数量 {n} 超过上限 {MAX_APP_NUM}");

    // 用户程序区绝不能和内核镜像重叠。见第 6 章 6.8 节 ——
    // 这条断言是补上的，早期版本靠运气才没出事。
    extern "C" {
        static ekernel: u8;
    }
    let kernel_end = &raw const ekernel as usize;
    assert!(
        kernel_end <= APP_BASE_ADDRESS,
        "内核镜像终点 {:#x} 越过了用户程序区起点 {:#x}，请调大 APP_BASE_ADDRESS",
        kernel_end,
        APP_BASE_ADDRESS
    );

    info!(
        "装载 {} 个用户程序（内核终点 {:#x}，程序区 {:#x}..{:#x}，栈区 {:#x}..{:#x}）：",
        n,
        kernel_end,
        APP_BASE_ADDRESS,
        app_region_end(),
        USER_STACK_BASE,
        crate::config::user_stack_region_end()
    );

    // Transaction boundary: reject even a malformed LAST app before any writes.
    for app_id in 0..n {
        parse_app(app_id)
            .validate_slot(app_base(app_id), APP_SIZE_LIMIT)
            .unwrap_or_else(|e| panic!("ELF rejected before copying: app {app_id}: {e}"));
    }
    let mut apps = alloc::vec::Vec::new();
    for app_id in 0..n {
        let (set, entry) = crate::mm::memory_set::MemorySet::from_elf(app_elf_bytes(app_id), app_id)
            .expect("ELF rejected before installing");
        info!("  [{}] ELF framed entry {:#x}", app_id, entry);
        apps.push(set);
    }
    crate::mm::memory_set::install_apps(apps).expect("install user mappings");

    // 我们刚把一大堆数据当作**代码**写进了内存。CPU 的取指单元可能还
    // 缓存着这些地址的旧内容，`fence.i` 让它丢弃指令缓存重新取指。
    //
    // SAFETY: fence.i 只影响取指缓存，没有其他副作用。
    unsafe {
        asm!("fence.i");
    }
}

/// 构造第 `app_id` 个程序的初始 [`TrapContext`]，压到它自己的内核栈上，
/// 返回压入后的栈顶地址。
pub fn init_app_cx(app_id: usize) -> usize {
    let (_, stack_top) = user_stack_range(app_id);
    let cx = TrapContext::app_init_context(app_entry(app_id), stack_top);
    let ptr = (kernel_stack_top(app_id) - size_of::<TrapContext>()) as *mut TrapContext;
    // SAFETY: 内核栈 8 KiB，减去 TrapContext 的 272 字节后仍在栈内。
    unsafe {
        ptr.write(cx);
    }
    ptr as usize
}
