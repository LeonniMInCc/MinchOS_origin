#!/usr/bin/env python3
"""Unchanged origin/main grader/engine/criteria; raw and paced transport results."""
from pathlib import Path
import hashlib, importlib.util, json, os, subprocess, sys, tempfile
ROOT=Path(__file__).resolve().parents[1]
E=ROOT/'docs/ch11-evidence'
# Match the local verification toolchain; inherited by grader and transport.
local_bin=Path.home()/'.local/share/minchos-tools/bin'
if (local_bin/'qemu-system-riscv64').exists():
    os.environ['PATH']=str(local_bin)+os.pathsep+os.environ.get('PATH','')
E.mkdir(exist_ok=True)

def paced():
    spec=importlib.util.spec_from_file_location('acceptance',ROOT/'tools/test-ch11.py')
    assert spec and spec.loader
    mod=importlib.util.module_from_spec(spec); spec.loader.exec_module(mod)
    commands=sys.stdin.read().splitlines()
    g=mod.Guest()
    try:
        g.until('ccnuos> ')
        for command in commands:
            if command=='exit':
                g.send('exit\r'); g.p.wait(timeout=20); break
            g.command(command)
    finally:
        g.close(); sys.stdout.buffer.write(g.data)
    return 0

def main():
    if '--transport' in sys.argv: return paced()
    scratch=Path(tempfile.mkdtemp(prefix='ch11-grader-',dir=os.environ.get('TMPDIR','/home/dynamit/.hermes/cache/scratch')))
    ref=subprocess.check_output(['git','rev-parse','origin/main'],cwd=ROOT,text=True).strip()
    provenance={'ref':ref,'files':{}}
    for name in ['tools/grade.py','tools/checker.py','docs/checkpoints.toml']:
        data=subprocess.check_output(['git','show',ref+':'+name],cwd=ROOT)
        path=scratch/name; path.parent.mkdir(exist_ok=True,parents=True); path.write_bytes(data)
        assert path.read_bytes()==data
        provenance['files'][name]=hashlib.sha256(data).hexdigest()
    (E/'grader-provenance.json').write_text(json.dumps(provenance,indent=2)+'\n')
    qemu=['qemu-system-riscv64','-machine','virt','-m','128M','-nographic','-bios','default','-kernel',str(ROOT/'os/target/riscv64gc-unknown-none-elf/release/os.bin')]
    for name,cmd in [('raw',qemu),('paced',[sys.executable,str(Path(__file__).resolve()),'--transport'])]:
        p=subprocess.run([sys.executable,str(scratch/'tools/grade.py'),'--ch','11','--json','--out',str(E/f'grade-{name}.json'),'--']+cmd,cwd=ROOT,stdout=subprocess.PIPE,stderr=subprocess.STDOUT,timeout=210)
        (E/f'grader-{name}.log').write_bytes(p.stdout)
        print(p.stdout.decode(),end='')
        assert p.returncode in (0,1)
    print('Original grader completed (read scores; no criteria changed).')
    return 0
if __name__=='__main__': raise SystemExit(main())