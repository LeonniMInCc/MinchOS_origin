#!/usr/bin/env python3
"""Run destructive ch06 experiments only in fresh TMPDIR copies; keep real logs."""
import difflib
import json
import os
import re
from pathlib import Path
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
LOGS = ROOT / 'docs/ch06-logs'

def edit(root, path, old, new):
    p = root / path
    s = p.read_text()
    if s.count(old) == 1:
        p.write_text(s.replace(old, new))
    else:
        pattern = r"\s+".join(re.escape(word) for word in old.split())
        matches = list(re.finditer(pattern, s))
        assert len(matches) == 1, (path, old, len(matches))
        m = matches[0]
        p.write_text(s[:m.start()] + new + s[m.end():])

def run(name, mutate, required, timeout=30, mode='release'):
    root = Path(tempfile.mkdtemp(prefix=f'ch06-{name}-', dir=os.environ['TMPDIR']))
    shutil.copytree(ROOT, root, dirs_exist_ok=True, ignore=shutil.ignore_patterns('.git', 'target', '.vscode', '__pycache__', 'ch06-logs'))
    mutate(root)
    changes = []
    for p in root.rglob('*'):
        if p.is_file() and p.suffix in ('.rs', '.py'):
            source = ROOT / p.relative_to(root)
            if source.exists() and source.read_bytes() != p.read_bytes():
                changes.extend(difflib.unified_diff(source.read_text().splitlines(True), p.read_text().splitlines(True), fromfile=str(p.relative_to(root)), tofile=str(p.relative_to(root))))
    (LOGS / f'{name}.patch').write_text(''.join(changes))
    build = subprocess.run(['make', 'build', f'MODE={mode}'], cwd=root, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    (LOGS / f'{name}-build.log').write_bytes(build.stdout)
    assert build.returncode == 0, build.stdout.decode(errors='replace')
    cmd = ['qemu-system-riscv64', '-machine', 'virt', '-m', '128M', '-nographic', '-bios', 'default', '-kernel', str(root/f'os/target/riscv64gc-unknown-none-elf/{mode}/os.bin')]
    try:
        proc = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=timeout)
        output, code = proc.stdout, proc.returncode
    except subprocess.TimeoutExpired as e:
        output, code = e.stdout or b'', 'timeout'
    (LOGS / f'{name}-qemu.log').write_bytes(output)
    text = output.decode(errors='replace')
    for marker in required:
        assert marker in text, (name, marker, text[-2000:])
    print(f'{name}: expected evidence found, exit={code}, scratch={root}', flush=True)
    return {'name': name, 'exit': code, 'scratch': str(root), 'required': required}

PROBE = '''
core::arch::global_asm!(".section .text", ".balign 4", ".global exercise_trap", "exercise_trap:", "j exercise_fault");
#[no_mangle]
pub extern "C" fn exercise_fault() -> ! {
    let cause: usize; let value: usize; let pc: usize;
    unsafe { core::arch::asm!("csrr {}, scause", out(reg) cause); core::arch::asm!("csrr {}, stval", out(reg) value); core::arch::asm!("csrr {}, sepc", out(reg) pc); }
    println!("EX1 trap scause={:#x} stval={:#x} sepc={:#x}", cause, value, pc);
    crate::sbi::shutdown(false)
}
'''

def excessive(root):
    edit(root, 'os/src/config.rs', '0x8800_0000', '0x9000_0000')
    edit(root, 'os/src/mm/mod.rs', '    selftest::run();', '''    selftest::run();
    extern "C" { fn exercise_trap(); }
    unsafe { core::arch::asm!("csrw stvec, {}", in(reg) exercise_trap as *const () as usize); }
    let mut count = 0;
    loop {
        if count % 4096 == 0 || count >= (0x88000000 - 0x80a00000) / 4096 - 1 {
            println!("EX1 allocating index={} next={:#x}", count, 0x80a00000usize + count * 4096);
        }
        let frame = frame_allocator::frame_alloc().unwrap();
        core::mem::forget(frame);
        count += 1;
    }''')
    p = root/'os/src/main.rs'
    p.write_text(p.read_text() + PROBE)

def no_zero(root):
    edit(root, 'os/src/mm/frame_allocator.rs', '        frame.bytes_mut().fill(0);', '        // exercise: deliberately omit zeroing')
    edit(root, 'os/src/mm/selftest.rs', '        assert_eq!(frame.ppn(), ppn);', '        assert_eq!(frame.ppn(), ppn);\n        println!("EX2 reused byte={:#x}", frame.bytes()[0]);')

def intermediate(root, level):
    edit(root, 'os/src/mm/page_table.rs', 'PageTableEntry::new(frame.ppn(), PteFlags::V)', f'PageTableEntry::new(frame.ppn(), if depth == {level} {{ PteFlags::V | PteFlags::R }} else {{ PteFlags::V }})')
    edit(root, 'os/src/mm/selftest.rs', '            assert_eq!(pt.table_pages(), count);', '''            println!("EX3 translate={:?}", pt.translate(vpn));
            pt.dump();
            assert_eq!(pt.table_pages(), count);''')

def overlap(root):
    edit(root, 'os/src/config.rs', '0x8080_0000', '0x8040_0000')
    edit(root, 'tools/build-user.py', 'APP_BASE_ADDRESS = 0x80800000', 'APP_BASE_ADDRESS = 0x80400000')
    edit(root, 'os/src/config.rs', '3 * 1024 * 1024', '8 * 1024 * 1024')
    edit(root, 'os/src/loader.rs', '    assert!(\n        kernel_end <= crate::config::APP_BASE_ADDRESS,\n        "kernel/app overlap"\n    );', '    // exercise: remove overlap guard')
    edit(root, 'os/src/main.rs', '    loader::load_apps();', '''    // Occupy and write six MiB of real heap blocks, not merely reserve capacity.
    let layout = core::alloc::Layout::from_size_align(65536, 4096).unwrap();
    let mut blocks = [core::ptr::null_mut::<u8>(); 96];
    let mut overlaps = 0;
    for p in &mut blocks {
        *p = unsafe { alloc::alloc::alloc(layout) };
        assert!(!p.is_null());
        unsafe { core::ptr::write_bytes(*p, 0x5a, 65536); }
        let start = *p as usize;
        if start < 0x80540000 && start + 65536 > 0x80400000 { overlaps += 1; }
    }
    println!("EX4 written_heap_bytes={} overlapping_blocks={}", 96*65536, overlaps);
    assert!(overlaps > 0);
    loader::load_apps();
    let mut corrupted = 0;
    for p in blocks {
        for offset in 0..65536 {
            if unsafe { p.add(offset).read_volatile() } != 0x5a { corrupted += 1; }
        }
    }
    println!("EX4 overwritten_live_heap_bytes={}", corrupted);
    assert!(corrupted > 0);
    crate::sbi::shutdown(false);''')

def main():
    LOGS.mkdir(parents=True, exist_ok=True)
    results = [
        run('exercise1', excessive, ['EX1 allocating index=30208 next=0x88000000', 'EX1 trap scause=0x7 stval=0x88000000']),
        run('exercise2', no_zero, ['EX2 reused byte=0xab', 'recycled frame not zero']),
        run('exercise3-root', lambda r: intermediate(r, 0), ['EX3 translate=None', 'dump L2', 'flags=0x03 leaf']),
        run('exercise3-middle', lambda r: intermediate(r, 1), ['EX3 translate=None', 'dump L1', 'flags=0x03 leaf']),
        run('exercise4', overlap, ['EX4 written_heap_bytes=6291456', 'EX4 overwritten_live_heap_bytes=']),
        run('exercise5', lambda r: None, ['dump L2', 'dump L1', 'dump L0', 'VA=0xffffffc000001000', '完全一致，无泄漏']),
    ]
    (LOGS/'exercises.json').write_text(json.dumps(results, ensure_ascii=False, indent=2)+'\n')

if __name__ == '__main__':
    main()
