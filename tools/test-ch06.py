#!/usr/bin/env python3
"""Additional real-guest negative tests and build-cache/failure regressions."""
import importlib.util
import json
import os
from pathlib import Path
import shutil
import struct
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
LOGS = ROOT/'docs/ch06-logs'
spec = importlib.util.spec_from_file_location('exercises', ROOT/'tools/exercise-ch06.py')
assert spec is not None and spec.loader is not None
ex = importlib.util.module_from_spec(spec)
spec.loader.exec_module(ex)

OOM = '''
    let before = frame_allocator::available();
    {
        let mut table = page_table::PageTable::new().unwrap();
        let data = frame_allocator::frame_alloc().unwrap();
        let mut held = alloc::vec::Vec::new();
        while frame_allocator::available() > 1 { held.push(frame_allocator::frame_alloc().unwrap()); }
        let vpn = address::VirtPageNum::new(0x12345).unwrap();
        assert_eq!(table.map(vpn, data.ppn(), page_table::PteFlags::R), Err(page_table::MapError::OutOfMemory));
        assert_eq!(table.table_pages(), 1);
        assert_eq!(frame_allocator::available(), 1);
        assert!(table.translate(vpn).is_none());
        let last = frame_allocator::frame_alloc().unwrap();
        assert!(frame_allocator::frame_alloc().is_none());
        assert!(page_table::PageTable::new().is_err());
        drop(last);
        drop(held);
        table.map(vpn, data.ppn(), page_table::PteFlags::R).unwrap();
        assert_eq!(table.translate(vpn).unwrap().ppn(), data.ppn());
        drop(table);
        assert_eq!(frame_allocator::available(), before-1); // mapping never owns data
        assert!(data.bytes().iter().all(|&b| b == 0));
    }
    assert_eq!(frame_allocator::available(), before);
    println!("OOM rollback/exhaustion/recovery/non-owning mapping PASS");
'''

def oom(root):
    ex.edit(root, 'os/src/config.rs', '0x8800_0000', '0x80a1_0000')
    ex.edit(root, 'os/src/mm/mod.rs', '    selftest::run();', '    selftest::run();'+OOM)

def guard(root):
    ex.edit(root, 'os/src/config.rs', '0x8080_0000', '0x8040_0000')

def main():
    LOGS.mkdir(parents=True, exist_ok=True)
    results = [ex.run('test-oom', oom, ['OOM rollback/exhaustion/recovery/non-owning mapping PASS', 'shutdown 页帧核对']), ex.run('test-overlap-guard', guard, ['kernel/app overlap'])]
    results.append(ex.run('test-oom-debug', oom, ['OOM rollback/exhaustion/recovery/non-owning mapping PASS', 'shutdown 页帧核对'], mode='debug'))
    root = Path(tempfile.mkdtemp(prefix='ch06-cache-', dir=os.environ['TMPDIR']))
    shutil.copytree(ROOT, root, dirs_exist_ok=True, ignore=shutil.ignore_patterns('.git', 'target', '.vscode', '__pycache__', 'ch06-logs'))
    transcript = []
    def command(cmd, cwd=root, success=True):
        p = subprocess.run(cmd, cwd=cwd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        transcript.append(f'$ {cmd!r}\n'+p.stdout.decode(errors='replace')+f'\nexit={p.returncode}\n')
        assert (p.returncode == 0) == success, transcript[-1]
    def validate(mode, base):
        kernel = (root/f'os/target/riscv64gc-unknown-none-elf/{mode}/os.bin').read_bytes()
        for i, source in enumerate(sorted((root/'user/src/bin').glob('*.rs'))):
            elf = root/f'user/target/riscv64gc-unknown-none-elf/{mode}/{source.stem}'
            entry = struct.unpack_from('<Q', elf.read_bytes(), 24)[0]
            assert entry == base + i * 0x20000
            assert elf.with_suffix('.bin').read_bytes() in kernel
        transcript.append(f'PASS {mode}: all 10 ELF entries and embedded bytes base={base:#x}\n')
    for mode in ['release', 'debug']:
        command(['make', 'build', f'MODE={mode}'])
        validate(mode, 0x80800000)
        ex.edit(root, 'tools/build-user.py', 'APP_BASE_ADDRESS = 0x80800000', 'APP_BASE_ADDRESS = 0x80c00000')
        command(['make', 'build', f'MODE={mode}'])
        validate(mode, 0x80c00000)
        ex.edit(root, 'tools/build-user.py', 'APP_BASE_ADDRESS = 0x80c00000', 'APP_BASE_ADDRESS = 0x80800000')
        command(['make', 'build', f'MODE={mode}'])
        validate(mode, 0x80800000)
    p = root/'user/src/bin/00hello_world.rs'
    p.write_text(p.read_text()+'\ncompile_error!("intentional stale-bin regression");\n')
    command(['make', 'build'], success=False)
    assert not (root/'user/target/riscv64gc-unknown-none-elf/release/00hello_world.bin').exists()
    command(['cargo', 'build', '--release'], cwd=root/'os', success=False)
    transcript.append('PASS failed user build removes old .bin; direct kernel build also fails loudly\n')
    (LOGS/'test-build-cache.log').write_text(''.join(transcript))
    results.append({'name': 'test-build-cache', 'scratch': str(root), 'pass': True})
    (LOGS/'tests.json').write_text(json.dumps(results, ensure_ascii=False, indent=2)+'\n')
    print('OOM, loader guard, cache rebase release/debug, stale-bin failure: PASS')

if __name__ == '__main__':
    main()
