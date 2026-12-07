#!/usr/bin/env python3
"""Reproducible normal-build checks. No mutations, commits, or remote access."""
import os
from pathlib import Path
import subprocess
ROOT = Path(__file__).resolve().parents[1]
E = ROOT/'docs/ch08-evidence'
E.mkdir(exist_ok=True)
def run(cmd, name, cwd=ROOT):
    result = subprocess.run(cmd,cwd=cwd,stdout=subprocess.PIPE,stderr=subprocess.STDOUT,timeout=180)
    (E/name).write_bytes(result.stdout)
    if result.returncode: print(result.stdout.decode(errors='replace'))
    result.check_returncode()
    print('PASS', name)
def main():
    for mode in ['release','debug']:
        run(['make',f'MODE={mode}','build'], f'build-{mode}.log')
        kernel = ROOT/f'os/target/riscv64gc-unknown-none-elf/{mode}/os'
        for src in sorted((ROOT/'user/src/bin').glob('*.rs')):
            elf = ROOT/f'user/target/riscv64gc-unknown-none-elf/{mode}/{src.stem}'
            assert elf.read_bytes() in kernel.read_bytes(), ('stale incbin', mode, src)
        run(['qemu-system-riscv64','-machine','virt','-m','128M','-nographic','-bios','default','-kernel',str(kernel)+'.bin'],f'{mode}.log')
        run(['python3','tools/test-ch08.py',str(E/f'{mode}.log')],f'test-{mode}.log')
        for crate in ['os','user']:
            run(['cargo','fmt','--','--check'],f'fmt-{crate}-{mode}.log',ROOT/crate)
            run(['cargo','clippy']+(['--release'] if mode=='release' else [])+['--','-D','warnings'],f'clippy-{crate}-{mode}.log',ROOT/crate)
    binary = Path(os.environ.get('TMPDIR','/home/dynamit/.hermes/cache/scratch'))/'ch08-elf-tests'
    run(['rustc','--edition=2021','--test','tools/test-elf.rs','-o',str(binary)],'host-build.log')
    run([str(binary)],'host-elf.log')
    run(['python3','tools/grade-ch08.py'],'grader.log')
if __name__ == '__main__': main()
