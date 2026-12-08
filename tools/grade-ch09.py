#!/usr/bin/env python3
"""Run unmodified grade/checker/checkpoints from ONE pinned instructor ref."""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile
ROOT = Path(__file__).resolve().parents[1]
E = ROOT/'docs/ch09-evidence'
E.mkdir(exist_ok=True)
REF = '269a2b5ae6d11d8ba646ec341f9572e5cdc48375'
ref = subprocess.check_output(['git','rev-parse',REF],cwd=ROOT,text=True).strip()
with tempfile.TemporaryDirectory(prefix='ch09-grade-',dir=os.environ.get('TMPDIR','/home/dynamit/.hermes/cache/scratch')) as tmp:
    d=Path(tmp)
    provenance={'ref':ref,'files':{}}
    for name in ['tools/grade.py','tools/checker.py','docs/checkpoints.toml']:
        data=subprocess.check_output(['git','show',f'{ref}:{name}'],cwd=ROOT)
        dest=d/name; dest.parent.mkdir(exist_ok=True); dest.write_bytes(data)
        provenance['files'][name]=hashlib.sha256(data).hexdigest()
    (E/'grader-provenance.json').write_text(json.dumps(provenance,indent=2)+'\n')
    cmd=['python3',str(d/'tools/grade.py'),'--ch','9','--json','--out',str(E/'grade.json'),'--','qemu-system-riscv64','-machine','virt','-m','128M','-nographic','-bios','default','-kernel',str(ROOT/'os/target/riscv64gc-unknown-none-elf/release/os.bin')]
    with (E/'grader.log').open('w') as f:
        result=subprocess.run(cmd,cwd=d,stdout=f,stderr=subprocess.STDOUT)
    print((E/'grade.json').read_text())
    raise SystemExit(result.returncode)
