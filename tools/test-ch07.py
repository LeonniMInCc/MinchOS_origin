#!/usr/bin/env python3
"""Host parser tests plus scratch-only build cache regression tests."""
import argparse
import importlib.util
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
LOGS = ROOT/'docs/ch07-assignment-logs'

def run(cmd, cwd, name, ok=True):
    r = subprocess.run(cmd, cwd=cwd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=180)
    LOGS.mkdir(exist_ok=True)
    (LOGS/f'{name}.log').write_bytes(r.stdout)
    assert (r.returncode == 0) == ok, r.stdout.decode(errors='replace')
    return r

def main():
    p = argparse.ArgumentParser()
    p.add_argument('--cache', action='store_true')
    a = p.parse_args()
    for profile, flags in [('debug',[]),('release',['-O'])]:
        exe = Path(os.environ['TMPDIR'])/f'ch07-elf-{profile}'
        run(['rustc','--edition=2021','--test','tools/test-elf.rs','-Dwarnings',*flags,'-o',str(exe)],ROOT,f'elf-{profile}-build')
        run([str(exe)],ROOT,f'elf-{profile}-test')
    if a.cache:
        scratch = Path(tempfile.mkdtemp(prefix='ch07-cache-',dir=os.environ['TMPDIR']))
        shutil.copytree(ROOT,scratch,dirs_exist_ok=True,ignore=shutil.ignore_patterns('.git','.vscode','target','__pycache__','ch07-logs'))
        run(['make','build','MODE=debug'],scratch,'cache-initial')
        source=scratch/'user/src/bin/00hello_world.rs'
        source.write_text(source.read_text().replace('你好，我是','CACHE-CH07 你好，我是'))
        run(['cargo','build'],scratch/'os','cache-stale-rejected',ok=False)
        run(['make','build','MODE=debug'],scratch,'cache-rebuild')
        raw=(scratch/'os/target/riscv64gc-unknown-none-elf/debug/os.bin').read_bytes()
        elf=(scratch/'user/target/riscv64gc-unknown-none-elf/debug/00hello_world').read_bytes()
        assert b'CACHE-CH07' in elf and elf in raw
        # Changed file order changes every affected --defsym and must relink.
        source.rename(source.with_name('11hello_world.rs'))
        run(['make','build','MODE=debug'],scratch,'cache-reorder')
        import struct
        for i,s in enumerate(sorted((scratch/'user/src/bin').glob('*.rs'))):
            e=scratch/f'user/target/riscv64gc-unknown-none-elf/debug/{s.stem}'
            assert struct.unpack_from('<Q',e.read_bytes(),24)[0] == 0x80800000+i*0x20000
        print('cache source/edit/order/embedded ELF PASS',scratch)
    print('ELF host tests debug/release PASS')

if __name__ == '__main__': main()
