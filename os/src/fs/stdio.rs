//! 标准输入走 UART 中断缓冲；输出仍通过 SBI。

use super::File;
use crate::mm::UserBuffer;

/// 标准输入（fd 0）。
pub struct Stdin;

/// 标准输出（fd 1 和 fd 2）。
pub struct Stdout;

impl File for Stdin {
    fn readable(&self) -> bool {
        true
    }

    fn writable(&self) -> bool {
        false
    }

    /// 无输入时进入 UART 等待队列，由接收中断唤醒；每次返回一个字节。
    fn read(&self, mut buf: UserBuffer) -> Option<usize> {
        if buf.is_empty() {
            return Some(0);
        }
        *buf.bytes_mut().next()? = crate::uart::read_char();
        Some(1)
    }

    fn write(&self, _buf: UserBuffer) -> Option<usize> {
        error!("不能往标准输入里写");
        None
    }
}

impl File for Stdout {
    fn readable(&self) -> bool {
        false
    }

    fn writable(&self) -> bool {
        true
    }

    fn read(&self, _buf: UserBuffer) -> Option<usize> {
        error!("不能从标准输出里读");
        None
    }

    fn write(&self, buf: UserBuffer) -> Option<usize> {
        let len = buf.len();

        // 用户程序送来的是任意字节，不保证是合法 UTF-8。先收集再解码，
        // 这样跨页的多字节字符也不会被拆开。
        let bytes: alloc::vec::Vec<u8> = buf.bytes().collect();
        for chunk in bytes.utf8_chunks() {
            print!("{}", chunk.valid());
            if !chunk.invalid().is_empty() {
                // 非法字节用 U+FFFD 替换，而不是让内核 panic ——
                // 用户程序永远不该有能力搞崩内核。
                print!("\u{FFFD}");
            }
        }

        Some(len)
    }
}
