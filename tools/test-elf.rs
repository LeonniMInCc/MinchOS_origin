#[path = "../os/src/mm/elf.rs"]
mod elf;
fn image() -> Vec<u8> {
    let mut b = vec![0u8; 256];
    b[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
    b[16..18].copy_from_slice(&2u16.to_le_bytes());
    b[18..20].copy_from_slice(&243u16.to_le_bytes());
    b[20..24].copy_from_slice(&1u32.to_le_bytes());
    for (off,v) in [(24,0x80800000u64),(32,64),(64+8,200),(64+16,0x80800000),(64+32,4),(64+40,16)] { b[off..off+8].copy_from_slice(&v.to_le_bytes()); }
    for (off,v) in [(52,64u16),(54,56),(56,1)] {b[off..off+2].copy_from_slice(&v.to_le_bytes());}
    b[64..68].copy_from_slice(&1u32.to_le_bytes());
    b[68..72].copy_from_slice(&5u32.to_le_bytes());
    b
}
#[test]
fn rejects_filesz_larger_than_memsz() {
    let mut b = image();
    b[96..104].copy_from_slice(&32u64.to_le_bytes());
    assert!(elf::ElfFile::parse(&b).is_err());
}
#[test]
fn rejects_header_and_table_corruption() {
    for (off,value) in [(4,1u8),(5,2),(6,0),(16,3),(18,0),(20,0),(52,0),(54,0)] {
        let mut b = image(); b[off] = value; assert!(elf::ElfFile::parse(&b).is_err(), "offset {off}");
    }
    for size in 0..120 { assert!(elf::ElfFile::parse(&image()[..size]).is_err()); }
    let mut b = image(); b[32..40].copy_from_slice(&u64::MAX.to_le_bytes()); assert!(elf::ElfFile::parse(&b).is_err());
}
#[test]
fn valid_segments() {
    let b = image(); let e = elf::ElfFile::parse(&b).unwrap();
    assert_eq!(e.entry(), 0x80800000);
    assert!(e.validate_slot(0x80800000, 0x20000).is_ok());
    assert!(e.validate_slot(0x80820000, 0x20000).is_err());
    let ph = e.program_headers().next().unwrap();
    assert_eq!(e.segment_data(&ph).unwrap().len(),4);
    assert_eq!(elf::flags_str(ph.flags), ['R','-','X']);
}
