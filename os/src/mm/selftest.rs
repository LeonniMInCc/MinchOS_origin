//! Assertions exercise real RAM and the same walker used by callers.
use super::address::*;
use super::frame_allocator::*;
use super::page_table::*;

pub fn run() {
    assert!(PhysAddr::new(1usize << 56).is_err());
    assert!(VirtAddr::new(1usize << 39).is_err());
    assert!(VirtAddr::new(1usize << 38).is_err());
    assert!(VirtAddr::new(0xffff_ffc0_0000_0000).is_ok());
    assert!(PhysPageNum::try_from(PhysAddr::new(0x1234).unwrap()).is_err());
    assert!(VirtPageNum::try_from(VirtAddr::new(0x1234).unwrap()).is_err());
    assert_eq!(PhysAddr::new(0x1234).unwrap().floor().value(), 1);
    assert_eq!(PhysAddr::new(0x1234).unwrap().ceil().unwrap().value(), 2);
    assert!(VirtAddr::new(usize::MAX).unwrap().ceil().is_err());
    assert_eq!(
        VirtAddr::new(0x123456789).unwrap().floor().indexes(),
        [4, 282, 86]
    );
    let high = VirtAddr::new(0xffff_ffc0_0000_1000).unwrap();
    assert_eq!(
        high.floor().addr(),
        VirtAddr::new(0xffff_ffc0_0000_1000).unwrap()
    );
    info!("地址自检通过：对齐/宽度/SV39 canonical/高地址往返");

    let mut tiny = StackFrameAllocator::new(10, 12);
    assert!(tiny.dealloc(9).is_err());
    assert!(tiny.dealloc(10).is_err());
    assert_eq!(tiny.alloc(), Some(10));
    assert_eq!(tiny.alloc(), Some(11));
    assert_eq!(tiny.alloc(), None);
    tiny.dealloc(10).unwrap();
    assert!(tiny.dealloc(10).is_err());
    assert!(tiny.dealloc(12).is_err());
    assert_eq!(tiny.alloc(), Some(10));
    tiny.dealloc(10).unwrap();
    tiny.dealloc(11).unwrap();
    assert_eq!(tiny.available(), 2);
    let baseline = available();
    {
        let mut frame = frame_alloc().unwrap();
        let ppn = frame.ppn();
        frame.bytes_mut().fill(0xAB);
        drop(frame);
        let frame = frame_alloc().unwrap();
        assert_eq!(frame.ppn(), ppn);
        assert!(
            frame.bytes().iter().all(|&b| b == 0),
            "recycled frame not zero"
        );
    }
    assert_eq!(available(), baseline);
    info!("页帧自检通过：分配/复用/清零/回收均正确");
    {
        let data = frame_alloc().unwrap();
        let mut pt = PageTable::new().unwrap();
        assert_eq!(pt.table_pages(), 1);
        let flags = PteFlags::R | PteFlags::W | PteFlags::U | PteFlags::A | PteFlags::D;
        for (vpn, count) in [(0x10000, 3), (0x10001, 3), (0x10200, 4), (0x50000, 6)] {
            let vpn = VirtPageNum::new(vpn).unwrap();
            pt.map(vpn, data.ppn(), flags).unwrap();
            assert_eq!(pt.table_pages(), count);
            assert_eq!(pt.translate(vpn).unwrap().ppn(), data.ppn());
            assert_eq!(pt.translate(vpn).unwrap().flags(), flags | PteFlags::V);
            info!("table ownership: VPN={:#x} pages={}", vpn.value(), count);
        }
        let vpn = VirtPageNum::new(0x10000).unwrap();
        assert_eq!(pt.map(vpn, data.ppn(), flags), Err(MapError::AlreadyMapped));
        assert_eq!(
            pt.map(VirtPageNum::new(0x60000).unwrap(), data.ppn(), PteFlags::W),
            Err(MapError::InvalidFlags)
        );
        assert_eq!(
            pt.map(VirtPageNum::new(0x60000).unwrap(), data.ppn(), PteFlags::U),
            Err(MapError::InvalidFlags)
        );
        assert_eq!(
            pt.translate_va(VirtAddr::new(0x10000321).unwrap())
                .unwrap()
                .value(),
            data.ppn().addr().value() + 0x321
        );
        let high = VirtAddr::new(0xffff_ffc0_0000_1000).unwrap().floor();
        pt.map(high, data.ppn(), PteFlags::X | PteFlags::G).unwrap();
        assert_eq!(
            pt.translate(high).unwrap().flags(),
            PteFlags::X | PteFlags::G | PteFlags::V
        );
        pt.dump();
        pt.unmap(vpn).unwrap();
        assert!(pt.translate(vpn).is_none());
        assert_eq!(pt.unmap(vpn), Err(MapError::NotMapped));
        assert!(pt.translate(VirtPageNum::new(0x70000).unwrap()).is_none());
        assert_eq!(pt.token() >> 60, 8);
        info!("页表 token={:#x} (not installed)", pt.token());
    }
    assert_eq!(available(), baseline);
    info!("页表自检通过：SV39 三级映射、权限位、解除映射、RAII 回收均正确");
    info!(
        "页帧核对：before={} after={} 完全一致，无泄漏",
        baseline,
        available()
    );
    let satp: usize;
    unsafe {
        core::arch::asm!("csrr {}, satp", out(reg) satp);
    }
    assert_eq!(satp, 0);
    info!("satp hardware={:#x}", satp);
}
