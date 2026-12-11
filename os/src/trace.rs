//! 编译期可关闭的串口事件。单核、内核不可抢占；不分配堆内存，
//! 不读取 PCB/页帧锁，允许在这些对象的操作路径上调用。
use crate::sync::UPSafeCell;
use core::fmt::{self, Write};

const fn enabled(value: Option<&str>) -> bool {
    match value {
        Some(v) => matches!(v.as_bytes(), [b'1']),
        None => false,
    }
}
pub const ENABLED: bool = enabled(option_env!("TRACE"));
pub const DETAIL: bool = ENABLED && enabled(option_env!("TRACE_DETAIL"));

struct Counters {
    seq: usize,
    bytes: usize,
    emit_us: usize,
}
static COUNTERS: UPSafeCell<Counters> =
    // SAFETY: 单核、S 态关中断；事件输出不会再进入事件输出。
    unsafe {
        UPSafeCell::new(Counters {
            seq: 0,
            bytes: 0,
            emit_us: 0,
        })
    };

pub fn now() -> usize {
    crate::timer::get_time_us()
}
struct Serial(usize);
impl Write for Serial {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for byte in s.bytes() {
            crate::sbi::console_putchar(byte as usize);
        }
        self.0 += s.len();
        Ok(())
    }
}
#[inline]
pub fn event(kind: &str, fields: fmt::Arguments<'_>) -> usize {
    if !ENABLED {
        return 0;
    }
    let start = now();
    let mut c = COUNTERS.exclusive_access();
    c.seq += 1;
    let mut out = Serial(0);
    writeln!(out, "@EV {} t={} seq={} {}", kind, start, c.seq, fields).unwrap();
    c.bytes += out.0;
    c.emit_us += now().saturating_sub(start);
    c.seq
}
pub fn finish(status: &str) {
    if ENABLED {
        let (seq, bytes, emit_us) = {
            let c = COUNTERS.exclusive_access();
            (c.seq, c.bytes, c.emit_us)
        };
        event(
            "end",
            format_args!(
                "status={} through_seq={} bytes={} emit_us={}",
                status, seq, bytes, emit_us
            ),
        );
    }
}
pub struct Hex<'a>(pub &'a str);
impl fmt::Display for Hex<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for byte in self.0.bytes() {
            write!(f, "{:02x}", byte)?;
        }
        Ok(())
    }
}
/// 在调用点守住参数求值；关闭时连 current_pid / 格式化串也消除。
#[macro_export]
macro_rules! event {
    ($kind:literal, $($arg:tt)*) => {
        if $crate::trace::ENABLED {
            $crate::trace::event($kind, format_args!($($arg)*));
        }
    };
}
