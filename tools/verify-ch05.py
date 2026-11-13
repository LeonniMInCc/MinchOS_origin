#!/usr/bin/env python3
"""Reproducible release/debug validation and unchanged upstream grader."""
import argparse
import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
LOGS = ROOT / 'docs/ch05-logs'

def run(cmd, name, cwd=ROOT):
    p = subprocess.run(cmd, cwd=cwd, capture_output=True, timeout=600)
    (LOGS / name).write_bytes(p.stdout + p.stderr)
    assert p.returncode == 0, (cmd, (p.stdout + p.stderr).decode(errors='replace')[-4000:])
    print('PASS', name, flush=True)

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--exercises', action='store_true')
    a = ap.parse_args()
    LOGS.mkdir(parents=True, exist_ok=True)
    run(['rustc', '--version', '--verbose'], 'toolchain.log')
    for mode in ('release', 'debug'):
        run(['make', 'build', f'MODE={mode}'], f'build-{mode}.log')
        image = (ROOT / f'os/target/riscv64gc-unknown-none-elf/{mode}/os.bin').read_bytes()
        for source in (ROOT / 'user/src/bin').glob('*.rs'):
            binary = ROOT / f'user/target/riscv64gc-unknown-none-elf/{mode}/{source.stem}.bin'
            assert binary.read_bytes() in image, f'stale incbin: {mode}/{source.stem}'
        run([sys.executable, 'tools/test-ch05.py', '--mode', mode], f'test-{mode}.log')
        run(['cargo', 'clippy'] + (['--release'] if mode == 'release' else []) + ['--', '-D', 'warnings'], f'clippy-{mode}.log', ROOT / 'os')
    for crate in ('os', 'user'):
        run(['cargo', 'fmt', '--check'], f'fmt-{crate}.log', ROOT / crate)
    # GDB measures the saved PC after rearming, before scheduling, in the real binary.
    spec = importlib.util.spec_from_file_location('exercise', ROOT / 'tools/exercise-ch05.py')
    assert spec is not None and spec.loader is not None
    ex = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(ex)
    lines = (ROOT / 'os/src/trap/mod.rs').read_text().splitlines()
    line = next(i for i, s in enumerate(lines, 1) if 'crate::task::preempt_current_and_run_next();' in s)
    text = ex.gdb(ROOT, 'normal-timer', [
        'break *trap_handler if $scause == 0x8000000000000005', 'continue',
        'set $frame=$a0', 'set $before=*(unsigned long*)($frame+264)', 'disable 1',
        f'break src/trap/mod.rs:{line}', 'continue',
        'printf "NORMAL sepc_before=%lx sepc_after=%lx SAME=%d SIE=%ld STIE=%ld SPP=%ld SPIE=%ld\\n", $before, *(unsigned long*)($frame+264), $before==*(unsigned long*)($frame+264), ($sstatus>>1)&1, ($sie>>5)&1, ($sstatus>>8)&1, ($sstatus>>5)&1',
    ], mode='debug')
    assert 'SAME=1 SIE=0 STIE=1 SPP=0 SPIE=0' in text, text
    with tempfile.TemporaryDirectory(prefix='ch05-grader-') as temp:
        dst = Path(temp)
        ref = subprocess.check_output(['git', 'rev-parse', 'origin/main'], cwd=ROOT, text=True).strip()
        for path in ('tools/grade.py', 'tools/checker.py', 'docs/checkpoints.toml'):
            target = dst / path
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(subprocess.check_output(['git', 'show', f'{ref}:{path}'], cwd=ROOT))
        cmd = [sys.executable, str(dst / 'tools/grade.py'), '--ch', '5', '--json', '--out', str(LOGS / 'upstream-grader.json'), '--'] + ex.qemu(ROOT)
        p = subprocess.run(cmd, capture_output=True, timeout=120)
        (LOGS / 'upstream-grader.log').write_text(f'ref={ref}\nexit={p.returncode}\n' + (p.stdout+p.stderr).decode(errors='replace'))
        report = json.loads((LOGS / 'upstream-grader.json').read_text())
        print(f'UPSTREAM: {report["earned"]}/{report["total"]}; failed_checks={report["failed_checks"]} (see exact reasons in JSON)', flush=True)
        assert p.returncode in (0, 1)
    if a.exercises:
        run([sys.executable, 'tools/exercise-ch05.py'], 'exercises.log')
    print('DONE: runtime checks passed; upstream grading is reported separately, not overridden.')

if __name__ == '__main__':
    main()
