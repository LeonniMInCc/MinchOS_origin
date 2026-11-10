#!/usr/bin/env python3
"""第4章练习1—4，仅在 TMPDIR 下的独立副本中变异，绝不修改工作树源码。"""
import importlib.util
import os
from pathlib import Path
import re
import shutil
import socket
import struct
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
LOGS = ROOT / 'docs/ch04-logs'
TARGET = 'riscv64gc-unknown-none-elf/release'


def copy_tree(parent, name):
    dst = parent / name
    shutil.copytree(ROOT, dst, ignore=shutil.ignore_patterns('.git', 'target', '__pycache__', 'ch04-logs'))
    return dst


def edit(path, old, new):
    src = path.read_text()
    assert old in src, (path, old)
    path.write_text(src.replace(old, new))


def build(dst, name):
    p = subprocess.run(['make', 'build'], cwd=dst, capture_output=True, timeout=180)
    (LOGS / f'{name}-build.log').write_bytes(p.stdout + p.stderr)
    assert p.returncode == 0, (name, p.stderr.decode(errors='replace'))


def qemu(dst):
    return ['qemu-system-riscv64', '-machine', 'virt', '-nographic', '-bios', 'default', '-kernel', str(dst / f'os/target/{TARGET}/os.bin')]


def boot(dst, name, seconds=10):
    proc = subprocess.Popen(qemu(dst), stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    timeout = False
    try:
        data, _ = proc.communicate(timeout=seconds)
    except subprocess.TimeoutExpired:
        timeout = True
        proc.kill()
        data, _ = proc.communicate()
    text = re.sub(r'\x1b\[[0-9;]*m', '', data.decode(errors='replace'))
    (LOGS / f'{name}.log').write_text(text + f'\nHOST: timed_out={timeout}, returncode={proc.returncode}\n')
    return text, timeout


def main():
    LOGS.mkdir(parents=True, exist_ok=True)
    # tempfile obeys TMPDIR; Hermes points it to its scratch directory.
    with tempfile.TemporaryDirectory(prefix='ch04-exercises-') as temp:
        parent = Path(temp)
        dst = copy_tree(parent, 'hog')
        edit(dst / 'user/src/bin/04power_hog.rs', '    let mut power = 1u64;', '    loop { core::hint::spin_loop(); }\n    #[allow(unreachable_code)]\n    let mut power = 1u64;')
        build(dst, 'hog')
        text, timed_out = boot(dst, 'hog', 3)
        assert timed_out and '[C] 第 0 轮' in text and '[霸占者]' in text
        assert '[A] 第 1 轮' not in text and '全部执行完毕' not in text

        dst = copy_tree(parent, 'bad-sp')
        edit(dst / 'os/src/trap/trap.S', '__restore:\n', '__restore:\n    mv sp, a0\n')
        build(dst, 'bad-sp')
        with socket.socket() as s:
            s.bind(('127.0.0.1', 0))
            port = s.getsockname()[1]
        serial = open(LOGS / 'bad-sp-serial.log', 'wb')
        proc = subprocess.Popen(qemu(dst) + ['-S', '-gdb', f'tcp:127.0.0.1:{port}'], stdout=serial, stderr=subprocess.STDOUT)
        try:
            commands = [
                'set architecture riscv:rv64', f'target remote 127.0.0.1:{port}',
                'break *__restore', 'continue',
                'printf "BEFORE sp=0x%lx a0=0x%lx\\n", $sp, $a0',
                'x/i $pc', 'set $oldsp=$sp', 'set $olda0=$a0', 'si',
                'printf "AFTER sp=0x%lx a0=0x%lx\\n", $sp, $a0',
                'printf "CHANGED=%d COPIED_A0=%d\\n", $sp != $oldsp, $sp == $olda0',
                'detach', 'quit',
            ]
            cmd = ['gdb', '-nx', '-batch', str(dst / f'os/target/{TARGET}/os')]
            for c in commands:
                cmd += ['-ex', c]
            p = subprocess.run(cmd, capture_output=True, timeout=20)
            text = (p.stdout + p.stderr).decode(errors='replace')
            (LOGS / 'bad-sp-gdb.log').write_text(text)
            assert p.returncode == 0 and 'CHANGED=1 COPIED_A0=1' in text, text
        finally:
            proc.kill()
            proc.wait()
            serial.close()
        text, timed_out = boot(dst, 'bad-sp', 3)
        assert '你好，我是' not in text  # 不假定所有 QEMU 版本都以同一种方式跑飞

        dst = copy_tree(parent, 'lowest')
        edit(dst / 'os/src/task/mod.rs', '(1..=m.count)\n            .map(|step| (old + step) % m.count)', '(0..m.count)')
        build(dst, 'lowest')
        text, timed_out = boot(dst, 'lowest')
        assert not timed_out
        rounds = re.findall(r'\[([ABC])\] 第 (\d) 轮', text)
        assert rounds == [(c, str(i)) for c in 'ABC' for i in range(4)], rounds
        assert '总切换次数：7' in text

        dst = copy_tree(parent, 'cache')
        script = dst / 'tools/build-user.py'
        edit(script, 'elf.unlink(missing_ok=True)', 'pass # elf.unlink(missing_ok=True)')
        edit(script, '            artifact.unlink()', '            pass # artifact.unlink()')
        # 仅删 unlink 时摘要仍保护构建；同时关闭摘要才能复现旧模型。
        edit(script, "digest = hashlib.sha256(script.encode()).hexdigest()[:16]", "digest = 'legacy'")
        build(dst, 'cache-before')
        a = dst / 'user/src/bin/01yield_a.rs'
        b = dst / 'user/src/bin/02yield_b.rs'
        swap = a.with_suffix('.swap')
        a.rename(swap)
        b.rename(a)
        swap.rename(b)
        build(dst, 'cache-renamed')  # 如 Cargo 正确识别重命名，不谎称必定跑飞
        text, timed_out = boot(dst, 'cache-renamed')
        assert not timed_out
        observed = re.findall(r'\[([ABC])\] 第 (\d) 轮', text)
        expected = [(c, str(i)) for i in range(4) for c in 'BAC']
        assert observed in (expected, [(c, str(i)) for i in range(4) for c in 'ABC'])
        (LOGS / 'cache-rename-result.log').write_text(f'expected after swapping source prefixes: {expected}\nobserved: {observed}\nstale_source_cache={observed != expected}\n')
        out = dst / f'user/target/{TARGET}'
        linker = out / '00hello_world.ld'
        edit(linker, '0x80400000', '0x80420000')
        env = dict(os.environ, RUSTFLAGS=f'-Clink-arg=-T{linker} -Cmetadata=legacy')
        p = subprocess.run(['cargo', 'build', '--release', '--bin', '00hello_world'], cwd=dst / 'user', env=env, capture_output=True, timeout=60)
        assert p.returncode == 0
        entry = struct.unpack_from('<Q', (out / '00hello_world').read_bytes(), 24)[0]
        assert entry == 0x80400000, hex(entry)
        (LOGS / 'cache-stale.log').write_text((p.stdout+p.stderr).decode() + f'linker requested=0x80420000; actual ELF entry={entry:#x}\n')
        # 显式 unlink 后相同命令重新链接，证实根因是未跟踪脚本，而非脚本无效。
        (out / '00hello_world').unlink()
        p = subprocess.run(['cargo', 'build', '--release', '--bin', '00hello_world'], cwd=dst / 'user', env=env, capture_output=True, timeout=60)
        entry = struct.unpack_from('<Q', (out / '00hello_world').read_bytes(), 24)[0]
        (LOGS / 'cache-top-unlink.log').write_text((p.stdout+p.stderr).decode() + f'after top-level unlink ELF entry={entry:#x}\n')
        assert p.returncode == 0 and entry == 0x80400000
        for artifact in (out / 'deps').glob('00hello_world-*'):
            artifact.unlink()
        (out / '00hello_world').unlink()
        p = subprocess.run(['cargo', 'build', '--release', '--bin', '00hello_world'], cwd=dst / 'user', env=env, capture_output=True, timeout=60)
        entry = struct.unpack_from('<Q', (out / '00hello_world').read_bytes(), 24)[0]
        assert p.returncode == 0 and entry == 0x80420000
        (LOGS / 'cache-unlink-fixed.log').write_text((p.stdout+p.stderr).decode() + f'after unlink ELF entry={entry:#x}\n')
        shutil.copyfile(ROOT / 'tools/build-user.py', script)
        build(dst, 'cache-fixed')
        text, timed_out = boot(dst, 'cache-fixed')
        assert not timed_out and re.findall(r'\[([ABC])\] 第 (\d) 轮', text) == expected
    print('PASS exercises: hog timeout; GDB bad sp; lowest-ready AAAABBBBCCCC; cache stale then repaired (details in logs).')

if __name__ == '__main__':
    main()
