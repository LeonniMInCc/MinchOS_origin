//! 用户态的格式化输出。
//!
//! 和内核里的 `console.rs` 几乎一样，唯一的区别是最底层：
//! 内核直接 `ecall` 给 SBI 固件，用户程序 `ecall` 给**内核**。
//!
//! 这个对称性值得注意 —— 每一层都只认识自己下面那一层。

use crate::syscall::sys_write;
use core::fmt::{self, Write};

const STDOUT: usize = 1;

// 格式化会多次调用 write_str；先在用户栈缓冲，短行只做一次 ecall，
// 避免时钟抢占把一行的数字/文字拆到别的任务输出中。长输出按 UTF-8 片段刷新。
struct Stdout {
    bytes: [u8; 512],
    len: usize,
}
impl Stdout {
    fn flush(&mut self) {
        if self.len != 0 {
            sys_write(STDOUT, &self.bytes[..self.len]);
            self.len = 0;
        }
    }
}
impl Write for Stdout {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        if s.len() > self.bytes.len() - self.len {
            self.flush();
        }
        if s.len() > self.bytes.len() {
            sys_write(STDOUT, s.as_bytes());
        } else {
            self.bytes[self.len..self.len + s.len()].copy_from_slice(s.as_bytes());
            self.len += s.len();
        }
        Ok(())
    }
}

pub fn print(args: fmt::Arguments) {
    let mut out = Stdout {
        bytes: [0; 512],
        len: 0,
    };
    out.write_fmt(args).unwrap();
    out.flush();
}

#[macro_export]
macro_rules! print {
    ($fmt: literal $(, $($arg: tt)+)?) => {
        $crate::console::print(format_args!($fmt $(, $($arg)+)?))
    };
}

#[macro_export]
macro_rules! println {
    () => {
        $crate::console::print(format_args!("\n"))
    };
    ($fmt: literal $(, $($arg: tt)+)?) => {
        $crate::console::print(format_args!(concat!($fmt, "\n") $(, $($arg)+)?))
    };
}
