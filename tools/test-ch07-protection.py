#!/usr/bin/env python3
"""Scratch-only negative USER permission tests; production apps are unchanged."""
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
LOGS = ROOT / 'docs/ch07-assignment-logs'

def main():
    scratch = Path(tempfile.mkdtemp(prefix='ch07-permissions-', dir=os.environ['TMPDIR']))
    shutil.copytree(ROOT, scratch, dirs_exist_ok=True, ignore=shutil.ignore_patterns('.git', '.vscode', 'target', '__pycache__', '*logs'))
    source = '''#![no_std]
#![no_main]
#[macro_use]
extern crate user_lib;
#[no_mangle]
fn main() -> i32 {
    println!("PROBE NAME");
    unsafe { BODY }
    panic!("PROTECTION FAILED NAME");
}
'''
    probes = {
        '11write_code': ('write-code', '(main as *const () as *mut u8).write_volatile(0);'),
        '12execute_stack': ('execute-stack', 'let code: [u32; 2] = [0x00008067, 0x00008067]; core::arch::asm!("jalr ra, 0({p})", p=in(reg) code.as_ptr(), out("ra") _);'),
    }
    for name, (label, body) in probes.items():
        (scratch / f'user/src/bin/{name}.rs').write_text(source.replace('NAME', label).replace('BODY', body))
    for mode in ['release', 'debug']:
        build = subprocess.run(['make', 'build', f'MODE={mode}'], cwd=scratch, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=180)
        (LOGS / f'protection-{mode}-build.log').write_bytes(build.stdout)
        assert build.returncode == 0, build.stdout.decode(errors='replace')
        kernel = scratch / f'os/target/riscv64gc-unknown-none-elf/{mode}/os.bin'
        run = subprocess.run(['qemu-system-riscv64', '-machine', 'virt', '-m', '128M', '-nographic', '-bios', 'default', '-kernel', str(kernel)], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60)
        (LOGS / f'protection-{mode}-qemu.log').write_bytes(run.stdout)
        text = run.stdout.decode(errors='replace')
        assert run.returncode == 0 and '[KERNEL PANIC]' not in text
        assert 'PROTECTION FAILED' not in text
        assert 'PROBE write-code' in text and 'StorePageFault，地址 0x8096' in text
        assert 'PROBE execute-stack' in text and 'InstructionPageFault，地址 0x80a' in text
        assert 'StorePageFault，地址 0x80200000' in text
        assert 'SUM 保持关闭' in text and '堆元数据也与启动基线一致，无泄漏' in text
        print(mode, 'code write / stack execution / kernel write denied; kernel survives PASS')
    print('scratch:', scratch)

if __name__ == '__main__':
    main()
