#!/usr/bin/env python3
"""逐个定址链接。unlink 强制重链接；链接脚本内容摘要进入 Cargo 指纹双重兜底。"""
import argparse
import hashlib
import os
from pathlib import Path
import struct
import subprocess

ROOT = Path(__file__).resolve().parents[1]
TARGET = 'riscv64gc-unknown-none-elf'

def main():
    p = argparse.ArgumentParser()
    p.add_argument('--mode', choices=['debug', 'release'], default='release')
    a = p.parse_args()
    user = ROOT / 'user'
    out = user / 'target' / TARGET / a.mode
    out.mkdir(parents=True, exist_ok=True)
    sysroot = Path(subprocess.check_output(['rustc', '--print', 'sysroot'], text=True).strip())
    objcopy = next(sysroot.glob('lib/rustlib/*/bin/llvm-objcopy'))
    template = (user / 'src/linker.ld').read_text()
    apps = sorted((user / 'src/bin').glob('*.rs'))
    assert 0 < len(apps) <= 16
    for i, src in enumerate(apps):
        base = 0x80400000 + i * 0x20000
        script = template.replace('0x80400000', hex(base))
        linker = out / f'{src.stem}.ld'
        linker.write_text(script)
        elf = out / src.stem
        elf.unlink(missing_ok=True)  # Cargo 不自动追踪链接脚本；不要删除此保障。
        # 新版 Cargo 能从 deps 恢复顶层 ELF，仅删顶层文件并不足够。
        for artifact in (out / 'deps').glob(f'{src.stem}-*'):
            artifact.unlink()
        env = dict(os.environ)
        digest = hashlib.sha256(script.encode()).hexdigest()[:16]
        env['RUSTFLAGS'] = f'-Clink-arg=-T{linker} -Cmetadata={digest}'
        subprocess.run(['cargo', 'build', '--bin', src.stem] + (['--release'] if a.mode == 'release' else []), cwd=user, env=env, check=True)
        raw = elf.read_bytes()
        entry = struct.unpack_from('<Q', raw, 24)[0]
        assert entry == base, (src.stem, hex(entry), hex(base))
        binary = elf.with_suffix('.bin')
        subprocess.run([str(objcopy), '--strip-all', str(elf), '-O', 'binary', str(binary)], check=True)
        assert binary.stat().st_size <= 0x20000
        print(f'[{i}] {src.stem} base={base:#x} size={binary.stat().st_size}', flush=True)

if __name__ == '__main__':
    main()
