#!/usr/bin/env python3
"""Static linker script + --defsym flags: Cargo fingerprints every app base."""
import argparse
import hashlib
import os
from pathlib import Path
import struct
import subprocess

ROOT = Path(__file__).resolve().parents[1]
TARGET = 'riscv64gc-unknown-none-elf'
APP_BASE_ADDRESS = 0x80800000

def main():
    p = argparse.ArgumentParser()
    p.add_argument('--mode', choices=['debug', 'release'], default='release')
    a = p.parse_args()
    user = ROOT / 'user'
    out = user / 'target' / TARGET / a.mode
    out.mkdir(parents=True, exist_ok=True)
    sysroot = Path(subprocess.check_output(['rustc', '--print', 'sysroot'], text=True).strip())
    objcopy = next(sysroot.glob('lib/rustlib/*/bin/llvm-objcopy'))
    digest = hashlib.sha256((user / 'src/linker.ld').read_bytes()).hexdigest()[:16]
    apps = sorted((user / 'src/bin').glob('*.rs'))
    assert 0 < len(apps) <= 16
    manifest = out / 'verified-inputs.txt'
    manifest.unlink(missing_ok=True)  # failed build cannot bless previous artifacts
    for i, src in enumerate(apps):
        base = APP_BASE_ADDRESS + i * 0x20000
        elf = out / src.stem
        binary = elf.with_suffix('.bin')
        binary.unlink(missing_ok=True)  # failed cargo must never leave an embeddable old bin
        env = dict(os.environ)
        env['RUSTFLAGS'] = f'-Clink-arg=-Tsrc/linker.ld -Clink-arg=--defsym=APP_BASE={base:#x} -Cmetadata={digest}'
        subprocess.run(['cargo', 'build', '--bin', src.stem] + (['--release'] if a.mode == 'release' else []), cwd=user, env=env, check=True)
        entry = struct.unpack_from('<Q', elf.read_bytes(), 24)[0]
        assert entry == base, (src.stem, hex(entry), hex(base))
        subprocess.run([str(objcopy), '--strip-all', str(elf), '-O', 'binary', str(binary)], check=True)
        assert binary.stat().st_size <= 0x20000
        print(f'[{i}] {src.stem} base={base:#x} entry={entry:#x} size={binary.stat().st_size}', flush=True)
    def fingerprint(data):
        h = 0xcbf29ce484222325
        for b in data:
            h = ((h ^ b) * 0x100000001b3) & ((1 << 64) - 1)
        return h
    inputs = sorted((user/'src').rglob('*')) + [user/'Cargo.toml', user/'Cargo.lock', user/'.cargo/config.toml', ROOT/'tools/build-user.py']
    inputs += [out/src.stem for src in apps]
    manifest.write_text(''.join(f'{fingerprint(f.read_bytes()):016x} {f.relative_to(ROOT)}\n' for f in inputs if f.is_file()))

if __name__ == '__main__':
    main()
