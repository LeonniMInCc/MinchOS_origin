"""Chapter 16 safe isolated builds and bounded serial captures (no old evidence writes)."""
import ch12_env  # noqa: F401
from ch14_guest import Guest, assert_clean
from pathlib import Path
import hashlib
import json
import os
import shutil
import subprocess
import tempfile
import time


def check(text, *, must=(), must_not=()):
    for marker in must_not:
        assert marker not in text, f"forbidden: {marker}"
    for marker in must:
        assert marker in text, f"missing: {marker}"


def digest(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def isolated(root, label):
    work = Path(tempfile.mkdtemp(prefix=f"ch16-{label}-", dir=os.environ["TMPDIR"]))
    source = work / "source"
    shutil.copytree(root, source, ignore=shutil.ignore_patterns('.git', 'target', 'fs.img', '*.img', 'docs', '__pycache__'))
    return source


def build(root, evidence, label, *, mode="release", trace="0", detail="0"):
    root, evidence = Path(root).resolve(), Path(evidence).resolve()
    scratch = Path(os.environ["TMPDIR"]).resolve()
    assert root.is_relative_to(scratch), "build requires isolated source under TMPDIR"
    evidence.mkdir(parents=True, exist_ok=True)
    work = Path(tempfile.mkdtemp(prefix=f"ch16-{label}-artifacts-", dir=scratch))
    disk = work / "disk.img"
    command = ['make', 'build', f'MODE={mode}', f'TRACE={trace}', f'TRACE_DETAIL={detail}', f'FS_IMG={disk}']
    result = subprocess.run(command, cwd=root, capture_output=True, text=True)
    (evidence / f'{label}-build.log').write_text(result.stdout + result.stderr)
    result.check_returncode()
    kernel = work / 'os.bin'
    shutil.copyfile(root / f'os/target/riscv64gc-unknown-none-elf/{mode}/os.bin', kernel)
    sources = {str(p.relative_to(root)): digest(p) for p in root.rglob('*')
               if p.is_file() and 'target' not in p.parts and p.suffix in ('.rs', '.toml', '.lock', '.ld', '.py')}
    meta = dict(command=command, source=str(root), kernel=str(kernel), disk=str(disk),
                kernel_sha256=digest(kernel), initial_disk_sha256=digest(disk), sources=sources)
    (evidence / f'{label}-build.json').write_text(json.dumps(meta, indent=2))
    return kernel, disk


def capture(evidence, label, kernel, disk, commands, *, modern=True, deadlock=False, clean=True, boot_failure=False):
    evidence = Path(evidence)
    disk = Path(disk).resolve()
    assert disk.is_relative_to(Path(os.environ['TMPDIR']).resolve()), 'only disposable scratch disks'
    guest = Guest(kernel, disk, modern=modern)
    begin = time.monotonic()
    meta: dict = dict(command=guest.command, commands=commands, kernel_sha256=digest(kernel), disk_before=digest(disk))
    try:
        if not boot_failure:
            guest.until('ccnuos> ')
            for command in commands:
                guest.send(command + '\n')
                if command == 'exit' or (deadlock and command in ('22deadlock', 'persistdead')):
                    break
                guest.until('ccnuos> ', timeout=60)
        guest.finish(timeout=60)
        assert not guest.timed_out, 'QEMU timeout'
        if clean:
            if deadlock:
                check(guest.text, must=['死锁：就绪队列已空'], must_not=['[KERNEL PANIC]', '[用户程序 panic]', '居然吃上了', '就绪队列已空，全部进程执行完毕'])
                assert guest.p.returncode in (0, 1)
            else:
                assert_clean(guest)
        return guest.text, meta
    finally:
        guest.close()
        meta.update(returncode=guest.p.returncode, timed_out=guest.timed_out, host_seconds=time.monotonic()-begin, disk_after=digest(disk))
        (evidence / f'{label}.log').write_text(guest.text)
        (evidence / f'{label}.json').write_text(json.dumps(meta, indent=2))
