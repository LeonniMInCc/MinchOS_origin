#!/usr/bin/env python3
"""Reproducible real build, runtime, formatter, linter and ELF host tests."""
from pathlib import Path
import os
import subprocess
ROOT=Path(__file__).resolve().parents[1]
E=ROOT/'docs/ch09-evidence'; E.mkdir(exist_ok=True)
env=dict(os.environ)
env.update(RUSTUP_HOME='/home/dynamit/.local/share/minchos-tools/rustup',CARGO_HOME='/home/dynamit/.local/share/minchos-tools/cargo')
env['PATH']='/home/dynamit/.local/share/minchos-tools/bin:/home/dynamit/.local/share/minchos-tools/cargo/bin:'+env['PATH']
def run(cmd,name,cwd=ROOT,timeout=120):
    with (E/name).open('w') as f:
        p=subprocess.run(cmd,cwd=cwd,env=env,stdout=f,stderr=subprocess.STDOUT,timeout=timeout)
    if p.returncode: print((E/name).read_text()); raise SystemExit(p.returncode)
for mode in ['release','debug']:
    run(['make','build','MODE='+mode],'build-'+mode+'.log')
    for crate in ['os','user']:
        run(['cargo','fmt','--check'],f'fmt-{crate}-{mode}.log',ROOT/crate)
        run(['cargo','clippy']+(['--release'] if mode=='release' else [])+['--','-D','warnings'],f'clippy-{crate}-{mode}.log',ROOT/crate)
    run(['qemu-system-riscv64','-machine','virt','-m','128M','-nographic','-bios','default','-kernel',f'os/target/riscv64gc-unknown-none-elf/{mode}/os.bin'],mode+'.log',timeout=60)
    run(['python3','tools/test-ch09.py',str(E/(mode+'.log'))],'test-'+mode+'.log')
binary=Path(env.get('TMPDIR','/home/dynamit/.hermes/cache/scratch'))/'ch09-test-elf'
run(['rustc','--edition=2021','--test','tools/test-elf.rs','-o',str(binary)],'host-build.log')
run([str(binary)],'host-elf.log')
print('release/debug build, QEMU acceptance, fmt, clippy and host ELF tests PASS')
