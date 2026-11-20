#!/usr/bin/env python3
"""Build/run actual 128 MiB guest; assertions are acceptance, not synthesized logs."""
import argparse
from pathlib import Path
import re
import struct
import subprocess

ROOT = Path(__file__).resolve().parents[1]

def main():
    p = argparse.ArgumentParser()
    p.add_argument('--mode', choices=['release', 'debug'], default='release')
    a = p.parse_args()
    logs = ROOT / 'docs/ch07-assignment-logs'
    logs.mkdir(parents=True, exist_ok=True)
    build = subprocess.run(['make', 'build', f'MODE={a.mode}'], cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    (logs / f'{a.mode}-build.log').write_bytes(build.stdout)
    assert build.returncode == 0, build.stdout.decode(errors='replace')
    assert b'warning:' not in build.stdout, 'build must have zero warnings'
    kernel = ROOT / f'os/target/riscv64gc-unknown-none-elf/{a.mode}/os.bin'
    raw = kernel.read_bytes()
    for i, src in enumerate(sorted((ROOT / 'user/src/bin').glob('*.rs'))):
        elf = ROOT / f'user/target/riscv64gc-unknown-none-elf/{a.mode}/{src.stem}'
        assert struct.unpack_from('<Q', elf.read_bytes(), 24)[0] == 0x80800000 + i * 0x20000
        assert elf.read_bytes() in raw, f'stale embedded {src.stem}'
    run = subprocess.run(['qemu-system-riscv64', '-machine', 'virt', '-m', '128M', '-nographic', '-bios', 'default', '-kernel', str(kernel)], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60)
    (logs / f'{a.mode}-qemu.log').write_bytes(run.stdout)
    text = re.sub(r'\x1b\[[0-9;]*m', '', run.stdout.decode(errors='replace'))
    assert 'SUM 保持关闭' in text, 'assignment requires SUM=0 with supervisor aliases'
    assert 'MapArea unaligned copy/overlap/rollback/drop PASS' in text
    assert 'ELF USER permissions and zero BSS verified' in text
    assert run.returncode == 0
    for marker in ['地址自检通过', '分配/复用/清零/回收均正确', 'SV39 三级映射、权限位、解除映射、RAII 回收均正确', '完全一致，无泄漏', '分页已开启：satp = 0x8', 'StorePageFault' , 'shutdown 页帧核对', '全部执行完毕']:
        assert marker in text, f'missing {marker}'
    assert '[KERNEL PANIC]' not in text
    fault = text.index('StorePageFault，地址 0x80200000')
    assert text.index('全部执行完毕') > fault, 'kernel must survive malicious app'
    assert '说明内存隔离没生效' not in text
    m = re.search(r'total=(\d+) available=(\d+) live_kernel_tables=(\d+)', text)
    assert m and int(m[1]) == int(m[2]) + int(m[3]) and int(m[3]) > 0
    m = re.search(r'分页已开启：satp = (0x[0-9a-f]+)，(\d+) 个逻辑段', text)
    assert m and int(m[1], 16) >> 60 == 8 and int(m[2]) == 6
    for task in ['[A] 四轮跑完', '[B] 四轮跑完', '[C] 四轮跑完', '[X] 全部算完', '[Y] 全部算完', '溢出参数也被挡住了']:
        assert task in text, task
    print(f'{a.mode}: ELF bases, embedded binaries, guest assertions, shutdown PASS')

if __name__ == '__main__':
    main()
