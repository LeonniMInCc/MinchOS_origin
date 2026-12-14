//! 系统调用分派。
//!
//! 系统调用是用户程序**唯一**能请内核办事的途径。用户程序执行 `ecall`，
//! CPU 从 U 态陷入 S 态，内核看一眼请求的是什么，办完再返回。
//!
//! # 调用约定
//!
//! 我们沿用 Linux 在 RISC-V 上的约定，这样以后想跑真实的用户程序会容易些：
//!
//! | 寄存器 | 用途           |
//! |--------|----------------|
//! | `a7`   | 系统调用号     |
//! | `a0`   | 第 1 个参数 / 返回值 |
//! | `a1`   | 第 2 个参数    |
//! | `a2`   | 第 3 个参数    |
//!
//! 调用号也和 Linux 保持一致（`write` = 64，`exit` = 93），
//! 都取自 `asm-generic/unistd.h`。

mod fs;
mod process;
mod sync;

use fs::{sys_close, sys_dup, sys_pipe, sys_read, sys_write};
use process::{sys_exec, sys_exit, sys_fork, sys_get_time, sys_getpid, sys_waitpid, sys_yield};

const SYSCALL_DUP: usize = 24;
const SYSCALL_PIPE: usize = 59;
const SYSCALL_CLOSE: usize = 57;
const SYSCALL_READ: usize = 63;
const SYSCALL_WRITE: usize = 64;
const SYSCALL_EXIT: usize = 93;
const SYSCALL_YIELD: usize = 124;
const SYSCALL_GET_TIME: usize = 169;
const SYSCALL_GETPID: usize = 172;
const SYSCALL_FORK: usize = 220;
const SYSCALL_EXEC: usize = 221;
const SYSCALL_WAITPID: usize = 260;

/// 分派一次系统调用。由 [`crate::trap::trap_handler`] 调用。
pub fn syscall(id: usize, args: [usize; 3]) -> isize {
    if !crate::trace::ENABLED {
        return dispatch(id, args);
    }
    let pid = crate::task::current_pid();
    let span = crate::trace::event("sys", format_args!("pid={} id={} phase=enter", pid, id));
    let ret = dispatch(id, args);
    if crate::trace::DETAIL {
        crate::trace::event(
            "sys",
            format_args!(
                "pid={} id={} phase={} span={} ret={}",
                pid,
                id,
                if id == SYSCALL_EXEC && ret == 0 {
                    "replace"
                } else {
                    "return"
                },
                span,
                ret
            ),
        );
    }
    ret
}

fn dispatch(id: usize, args: [usize; 3]) -> isize {
    crate::block::process_context_check();
    match id {
        1050 => sync::sys_rwlock_create(),
        1051..=1055 => sync::sys_rwlock(args[0], id),
        1023 => sync::sys_semaphore_try_down(args[0]),
        1040 => crate::stats::sys_stats(args[0]),
        1030 => sync::sys_condvar_create(),
        1031 => sync::sys_condvar_wait(args[0], args[1]),
        1032 => sync::sys_condvar_signal(args[0]),
        1033 => sync::sys_condvar_broadcast(args[0]),
        1020 => sync::sys_semaphore_create(args[0]),
        1021 => sync::sys_semaphore_down(args[0]),
        1022 => sync::sys_semaphore_up(args[0]),
        1010 => sync::sys_mutex_create(),
        1011 => sync::sys_mutex_lock(args[0]),
        1012 => sync::sys_mutex_unlock(args[0]),
        35 => {
            let Some(path) =
                crate::mm::translated_str(crate::task::current_user_token(), args[0], 28)
            else {
                return -1;
            };
            if crate::fs::unlink(&path) {
                0
            } else {
                -1
            }
        }
        56 => fs::sys_open(args[0], args[1]),
        62 => fs::sys_lseek(args[0], args[1] as isize, args[2]),
        1024 => fs::sys_listdir(args[0], args[1]),
        SYSCALL_DUP => sys_dup(args[0]),
        SYSCALL_PIPE => sys_pipe(args[0]),
        SYSCALL_CLOSE => sys_close(args[0]),
        SYSCALL_READ => sys_read(args[0], args[1], args[2]),
        SYSCALL_WRITE => sys_write(args[0], args[1], args[2]),
        SYSCALL_EXIT => sys_exit(args[0] as i32),
        SYSCALL_YIELD => sys_yield(),
        SYSCALL_GET_TIME => sys_get_time(),
        SYSCALL_GETPID => sys_getpid(),
        SYSCALL_FORK => sys_fork(),
        SYSCALL_EXEC => sys_exec(args[0]),
        SYSCALL_WAITPID => sys_waitpid(args[0] as isize, args[1]),
        _ => {
            // 用户程序请求了一个不存在的服务。
            // 这不该让内核崩溃 —— 返回错误码，让用户程序自己处理。
            error!("未知的系统调用号 {}，参数 {:?}", id, args);
            -1
        }
    }
}
