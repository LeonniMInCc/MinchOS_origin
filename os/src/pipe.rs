//! Anonymous pipe endpoints. Weak backreferences cannot keep an end alive.
use crate::fs::{File, UserBuffer};
use crate::{pipe_ring::Ring, sync::UPSafeCell, task};
use alloc::{
    sync::{Arc, Weak},
    vec::Vec,
};
struct State {
    ring: Ring,
    reader: Weak<Pipe>,
    writer: Weak<Pipe>,
}
pub struct Pipe {
    readable: bool,
    state: Arc<UPSafeCell<State>>,
}
pub fn make_pipe() -> (Arc<dyn File>, Arc<dyn File>) {
    // SAFETY: single hart, S-mode nonpreemptible; never yield with RefMut alive.
    let state = Arc::new(unsafe {
        UPSafeCell::new(State {
            ring: Ring::new(),
            reader: Weak::new(),
            writer: Weak::new(),
        })
    });
    let reader = Arc::new(Pipe {
        readable: true,
        state: state.clone(),
    });
    let writer = Arc::new(Pipe {
        readable: false,
        state: state.clone(),
    });
    {
        let mut s = state.exclusive_access();
        s.reader = Arc::downgrade(&reader);
        s.writer = Arc::downgrade(&writer);
    }
    (reader, writer)
}
impl File for Pipe {
    fn readable(&self) -> bool {
        self.readable
    }
    fn writable(&self) -> bool {
        !self.readable
    }
    fn read(&self, buf: UserBuffer) -> Option<usize> {
        if !self.readable {
            return None;
        }
        if buf.bytes.is_empty() {
            return Some(0);
        }
        loop {
            let mut s = self.state.exclusive_access();
            if s.ring.len() != 0 {
                let count = s.ring.len().min(buf.bytes.len());
                let mut bytes = Vec::with_capacity(count);
                for _ in 0..count {
                    bytes.push(s.ring.pop().unwrap());
                }
                drop(s);
                return buf.store(&bytes);
            }
            let eof = s.writer.strong_count() == 0;
            drop(s);
            if eof {
                return Some(0);
            }
            task::suspend_current_and_run_next();
        }
    }
    fn write(&self, buf: UserBuffer) -> Option<usize> {
        if self.readable {
            return None;
        }
        let mut sent = 0;
        while sent < buf.bytes.len() {
            let mut s = self.state.exclusive_access();
            // Simplified SIGPIPE: -1 before progress; partial count after progress.
            // Check even when there is spare capacity, not just when already full.
            if s.reader.strong_count() == 0 {
                return if sent == 0 { None } else { Some(sent) };
            }
            while sent < buf.bytes.len() && s.ring.push(buf.bytes[sent]) {
                sent += 1;
            }
            drop(s);
            if sent < buf.bytes.len() {
                task::suspend_current_and_run_next();
            }
        }
        Some(sent)
    }
}
