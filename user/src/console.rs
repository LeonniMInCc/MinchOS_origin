//! 用户态的格式化输出。
//!
//! 和内核里的 `console.rs` 几乎一样，唯一的区别是最底层：
//! 内核直接 `ecall` 给 SBI 固件，用户程序 `ecall` 给**内核**。
//!
//! 这个对称性值得注意 —— 每一层都只认识自己下面那一层。

use crate::syscall::sys_write;
use core::fmt::{self, Write};

const STDOUT: usize = 1;

struct Stdout {
    bytes: [u8; 512],
    used: usize,
}
impl Stdout {
    fn flush(&mut self) {
        if self.used != 0 {
            sys_write(STDOUT, &self.bytes[..self.used]);
            self.used = 0;
        }
    }
}
impl Write for Stdout {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for &byte in s.as_bytes() {
            if self.used == self.bytes.len() {
                self.flush();
            }
            self.bytes[self.used] = byte;
            self.used += 1;
        }
        Ok(())
    }
}
pub fn print(args: fmt::Arguments) {
    let mut output = Stdout {
        bytes: [0; 512],
        used: 0,
    };
    output.write_fmt(args).unwrap();
    output.flush();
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
