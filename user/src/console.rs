//! 用户态的格式化输出。
//!
//! 和内核里的 `console.rs` 几乎一样，唯一的区别是最底层：
//! 内核直接 `ecall` 给 SBI 固件，用户程序 `ecall` 给**内核**。
//!
//! 这个对称性值得注意 —— 每一层都只认识自己下面那一层。

use crate::syscall::sys_write;
use core::fmt::{self, Write};

const STDOUT: usize = 1;

// 一条短格式化输出缓冲后只做一次 write，避免不同进程的 println 片段交错。
// 超长输出分段，但每段都保持 UTF-8 边界。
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
    fn write_str(&mut self, mut s: &str) -> fmt::Result {
        while !s.is_empty() {
            let mut n = s.len().min(self.bytes.len() - self.len);
            while !s.is_char_boundary(n) {
                n -= 1;
            }
            if n == 0 {
                self.flush();
                continue;
            }
            self.bytes[self.len..self.len + n].copy_from_slice(&s.as_bytes()[..n]);
            self.len += n;
            s = &s[n..];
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
