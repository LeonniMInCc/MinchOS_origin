//! Checked address domains. No silently masked input and no safe raw-RAM references.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AddressError;
macro_rules! number {
    ($name:ident, $valid:expr) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
        pub struct $name(usize);
        impl $name {
            pub fn new(value: usize) -> Result<Self, AddressError> {
                if ($valid)(value) {
                    Ok(Self(value))
                } else {
                    Err(AddressError)
                }
            }
            pub fn value(self) -> usize {
                self.0
            }
        }
    };
}
number!(PhysAddr, |v: usize| v < (1usize << 56));
number!(PhysPageNum, |v: usize| v < (1usize << 44));
number!(VirtAddr, |v: usize| ((v as isize) << 25 >> 25) as usize
    == v);
number!(VirtPageNum, |v: usize| v < (1usize << 27));
macro_rules! address {
    ($addr:ident, $page:ident, $bits:literal) => {
        impl $addr {
            pub fn aligned(self) -> bool {
                self.0 & 4095 == 0
            }
            pub fn floor(self) -> $page {
                $page((self.0 >> 12) & ((1usize << $bits) - 1))
            }
            pub fn ceil(self) -> Result<$page, AddressError> {
                let value = self.0.checked_add(4095).ok_or(AddressError)? & !4095;
                Ok(Self::new(value)?.floor())
            }
        }
        impl TryFrom<$addr> for $page {
            type Error = AddressError;
            fn try_from(value: $addr) -> Result<Self, Self::Error> {
                if value.aligned() {
                    Ok(value.floor())
                } else {
                    Err(AddressError)
                }
            }
        }
    };
}
address!(PhysAddr, PhysPageNum, 44);
address!(VirtAddr, VirtPageNum, 27);
impl PhysPageNum {
    pub fn addr(self) -> PhysAddr {
        PhysAddr(self.0 << 12)
    }
}
impl VirtPageNum {
    pub fn addr(self) -> VirtAddr {
        VirtAddr(((self.0 << 37) as isize >> 25) as usize)
    }
    pub fn indexes(self) -> [usize; 3] {
        [(self.0 >> 18) & 511, (self.0 >> 9) & 511, self.0 & 511]
    }
}
