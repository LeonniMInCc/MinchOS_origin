#!/usr/bin/env python3
"""Run the byte-identical origin/main grader from one pinned local git ref."""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile
ROOT = Path(__file__).resolve().parents[1]
def main():
    ref = subprocess.check_output(['git','rev-parse','origin/main'], cwd=ROOT, text=True).strip()
    scratch = Path(tempfile.mkdtemp(prefix='ch08-grader-', dir=os.environ.get('TMPDIR', '/home/dynamit/.hermes/cache/scratch')))
    provenance = {'ref':ref, 'scratch':str(scratch), 'files':{}}
    for name in ['tools/grade.py','tools/checker.py','docs/checkpoints.toml']:
        data = subprocess.check_output(['git','show',f'{ref}:{name}'],cwd=ROOT)
        target = scratch/name
        target.parent.mkdir(parents=True,exist_ok=True)
        target.write_bytes(data)
        assert target.read_bytes() == data
        provenance['files'][name] = hashlib.sha256(data).hexdigest()
    evidence = ROOT/'docs/ch08-evidence'
    evidence.mkdir(exist_ok=True)
    (evidence/'grader-provenance.json').write_text(json.dumps(provenance,indent=2)+'\n')
    cmd = ['python3',str(scratch/'tools/grade.py'),'--ch','8','--json','--','qemu-system-riscv64','-machine','virt','-m','128M','-nographic','-bios','default','-kernel',str(ROOT/'os/target/riscv64gc-unknown-none-elf/release/os.bin')]
    result = subprocess.run(cmd,capture_output=True,text=True)
    (evidence/'grade.json').write_text(result.stdout)
    print(result.stdout, result.stderr)
    result.check_returncode()
if __name__ == '__main__': main()
