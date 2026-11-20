#!/usr/bin/env python3
"""Run unchanged grader/checker/checkpoints from ONE origin/main commit in scratch."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]

def main():
    p = argparse.ArgumentParser()
    p.add_argument('--mode', choices=['release', 'debug'], default='release')
    a = p.parse_args()
    ref = subprocess.check_output(['git', 'rev-parse', 'origin/main'], cwd=ROOT, text=True).strip()
    scratch = Path(tempfile.mkdtemp(prefix='ch07-grader-', dir=os.environ['TMPDIR']))
    files = {}
    for name in ['tools/grade.py', 'tools/checker.py', 'docs/checkpoints.toml']:
        data = subprocess.check_output(['git', 'show', f'{ref}:{name}'], cwd=ROOT)
        dest = scratch/name
        dest.parent.mkdir(parents=True, exist_ok=True)
        dest.write_bytes(data)
        assert dest.read_bytes() == data
        files[name] = hashlib.sha256(data).hexdigest()
    logs = ROOT/'docs/ch07-assignment-logs'
    logs.mkdir(parents=True, exist_ok=True)
    kernel = ROOT/f'os/target/riscv64gc-unknown-none-elf/{a.mode}/os.bin'
    assert kernel.exists(), 'run verify-ch07.py first'
    cmd = ['python3', str(scratch/'tools/grade.py'), '--ch', '7', '--json', '--out', str(logs/f'{a.mode}-grade.json'), '--', 'qemu-system-riscv64', '-machine', 'virt', '-m', '128M', '-nographic', '-bios', 'default', '-kernel', str(kernel)]
    run = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120)
    (logs/f'{a.mode}-grader.log').write_bytes(run.stdout)
    (logs/f'{a.mode}-grader-provenance.json').write_text(json.dumps({'ref': ref, 'files_sha256': files, 'scratch': str(scratch), 'command': cmd, 'returncode': run.returncode, 'kernel_sha256': hashlib.sha256(kernel.read_bytes()).hexdigest()}, indent=2)+'\n')
    print(run.stdout.decode(errors='replace'), end='')
    raise SystemExit(run.returncode)

if __name__ == '__main__':
    main()
