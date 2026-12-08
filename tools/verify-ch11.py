#!/usr/bin/env python3
"""Real release/debug build, QEMU, lints, host ELF tests and embedded-byte audits."""
from pathlib import Path
import hashlib, json, os, subprocess
ROOT=Path(__file__).resolve().parents[1]
E=ROOT/'docs/ch11-evidence'; E.mkdir(exist_ok=True)
env=dict(os.environ)
env.update(RUSTUP_HOME='/home/dynamit/.local/share/minchos-tools/rustup',CARGO_HOME='/home/dynamit/.local/share/minchos-tools/cargo')
env['PATH']='/home/dynamit/.local/share/minchos-tools/bin:/home/dynamit/.local/share/minchos-tools/cargo/bin:'+env['PATH']
def run(cmd,name,cwd=ROOT,timeout=300):
    with (E/name).open('w') as f:
        p=subprocess.run(cmd,cwd=cwd,env=env,stdout=f,stderr=subprocess.STDOUT,timeout=timeout)
    if p.returncode: print((E/name).read_text()); raise SystemExit(p.returncode)
if __name__=='__main__':
    checks=[]
    for mode in ['release','debug']:
        run(['make','build','MODE='+mode],'build-'+mode+'.log')
        for crate in ['os','user']:
            run(['cargo','fmt','--check'],f'fmt-{crate}-{mode}.log',ROOT/crate)
            run(['cargo','clippy']+(['--release'] if mode=='release' else [])+['--','-D','warnings'],f'clippy-{crate}-{mode}.log',ROOT/crate)
        run(['python3','tools/test-ch11.py','--mode',mode],'test-'+mode+'.log')
        kernel=(ROOT/f'os/target/riscv64gc-unknown-none-elf/{mode}/os.bin').read_bytes()
        for src in sorted((ROOT/'user/src/bin').glob('*.rs')):
            app=(ROOT/f'user/target/riscv64gc-unknown-none-elf/{mode}'/src.stem).read_bytes()
            offset=kernel.find(app)
            assert offset>=0, (mode,src.stem,'stale embedded ELF')
            checks.append(dict(mode=mode,app=src.stem,bytes=len(app),offset=offset,sha256=hashlib.sha256(app).hexdigest()))
    (E/'embedded-elfs.json').write_text(json.dumps(checks,indent=2)+'\n')
    binary=Path(env.get('TMPDIR','/home/dynamit/.hermes/cache/scratch'))/'ch11-test-elf'
    run(['rustc','--edition=2021','--test','tools/test-elf.rs','-o',str(binary)],'host-build.log')
    run([str(binary)],'host-elf.log')
    ring=binary.with_name('ch11-test-ring')
    run(['rustc','--edition=2021','--test','os/src/pipe_ring.rs','-o',str(ring)],'host-ring-build.log')
    run([str(ring)],'host-ring.log')
    print('release/debug build, QEMU acceptance, fmt, clippy, embedded ELF bytes and host tests PASS')