#!/usr/bin/env python3
"""Format, host tests, strict Clippy, parser tests and both kernel profiles."""
import ch12_env  # noqa: F401
import json
import os
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / 'docs/ch15-evidence'


def run(name, command, cwd=ROOT, env=None):
    proc = subprocess.run(command, cwd=cwd, env=env, capture_output=True, text=True)
    (OUT / (name + '.log')).write_text(proc.stdout + proc.stderr)
    if proc.returncode:
        raise RuntimeError(f'{name} failed ({proc.returncode}):\n{proc.stdout}{proc.stderr}')
    print(name, 'PASS', flush=True)
    return {'name': name, 'command': command, 'returncode': proc.returncode}


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    checks = []
    with tempfile.TemporaryDirectory(prefix='ch15-tests-', dir=os.environ['TMPDIR']) as tmp:
        scratch = Path(tmp)
        for crate in ['easy-fs', 'easy-fs-fuse', 'os', 'user']:
            checks.append(run('fmt-' + crate, ['cargo', 'fmt', '--', '--check'], ROOT / crate))
        checks.append(run('parser-tests', ['python3', 'tools/test_trace.py', '-v']))
        for mode in ['release', 'debug']:
            flags = ['--release'] if mode == 'release' else []
            for crate in ['easy-fs', 'easy-fs-fuse']:
                checks.append(run(f'host-test-{crate}-{mode}',
                                  ['cargo', 'test', '--manifest-path', f'{crate}/Cargo.toml', *flags]))
            for crate in ['easy-fs', 'easy-fs-fuse', 'os', 'user']:
                target = ['--all-targets'] if crate.startswith('easy-fs') else ['--bins']
                checks.append(run(f'clippy-{crate}-{mode}',
                                  ['cargo', 'clippy', *target, *flags, '--', '-D', 'warnings'], ROOT / crate))
            for detail in ['0', '1']:
                env = dict(os.environ, TRACE='1', TRACE_DETAIL=detail, LOG='ERROR')
                checks.append(run(f'clippy-trace-{detail}-{mode}',
                                  ['cargo', 'clippy', '--bins', *flags, '--', '-D', 'warnings'],
                                  ROOT / 'os', env))
            checks.append(run('build-' + mode, ['make', 'build', 'MODE=' + mode,
                                              'FS_IMG=' + str(scratch / (mode + '.img'))]))
            test = scratch / ('elf-test-' + mode)
            checks.append(run('elf-compile-' + mode,
                              ['rustc', '--edition', '2021', '--test', 'os/src/mm/elf.rs',
                               '-o', str(test), *(['-O'] if mode == 'release' else [])]))
            env = dict(os.environ, CH13_ELF=str(ROOT / f'user/target/riscv64gc-unknown-none-elf/{mode}/00hello_world.elf'))
            checks.append(run('elf-test-' + mode, [str(test)], env=env))
    (OUT / 'tests.json').write_text(json.dumps(checks, ensure_ascii=False, indent=2) + '\n')


if __name__ == '__main__':
    main()
