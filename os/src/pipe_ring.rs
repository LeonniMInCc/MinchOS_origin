//! Bounded byte ring; no allocation or scheduler dependencies.
pub const RING_SIZE: usize = 32;
pub struct Ring {
    data: [u8; RING_SIZE],
    head: usize,
    len: usize,
}
impl Ring {
    pub fn new() -> Self {
        Self {
            data: [0; RING_SIZE],
            head: 0,
            len: 0,
        }
    }
    pub fn len(&self) -> usize {
        self.len
    }
    pub fn push(&mut self, byte: u8) -> bool {
        if self.len == RING_SIZE {
            return false;
        }
        self.data[(self.head + self.len) % RING_SIZE] = byte;
        self.len += 1;
        true
    }
    pub fn pop(&mut self) -> Option<u8> {
        if self.len == 0 {
            return None;
        }
        let byte = self.data[self.head];
        self.head = (self.head + 1) % RING_SIZE;
        self.len -= 1;
        Some(byte)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn full_empty_wrap_binary() {
        let mut r = Ring::new();
        assert_eq!(r.pop(), None);
        for round in 0..256 {
            for i in 0..RING_SIZE {
                assert!(r.push((round + i) as u8));
            }
            assert!(!r.push(99));
            assert_eq!(r.len(), RING_SIZE);
            for i in 0..RING_SIZE {
                assert_eq!(r.pop(), Some((round + i) as u8));
            }
            assert_eq!(r.pop(), None);
            assert!(r.push(0));
            assert_eq!(r.pop(), Some(0));
        }
    }
}
