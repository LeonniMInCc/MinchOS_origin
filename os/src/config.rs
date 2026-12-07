//! Chapter 8 virtual layout. User VAs no longer reserve physical slots.
pub const KERNEL_HEAP_SIZE: usize = 3 * 1024 * 1024;
pub const APP_BASE_ADDRESS: usize = 0x10000;
pub const APP_SIZE_LIMIT: usize = 0x20000;
pub const USER_STACK_SIZE: usize = 8192;
pub const KERNEL_STACK_SIZE: usize = 8192;
pub const MAX_APP_NUM: usize = 16;
pub const PAGE_SIZE: usize = 4096;
pub const MEMORY_END: usize = 0x88000000;
pub const TRAMPOLINE: usize = usize::MAX - PAGE_SIZE + 1;
pub const TRAP_CONTEXT: usize = TRAMPOLINE - PAGE_SIZE;
pub const fn user_stack_range(_id: usize) -> (usize, usize) {
    let bottom = APP_BASE_ADDRESS + APP_SIZE_LIMIT + PAGE_SIZE;
    (bottom, bottom + USER_STACK_SIZE)
}
pub const fn kernel_stack_position(id: usize) -> (usize, usize) {
    let top = TRAP_CONTEXT - id * (KERNEL_STACK_SIZE + PAGE_SIZE);
    (top - KERNEL_STACK_SIZE, top)
}
