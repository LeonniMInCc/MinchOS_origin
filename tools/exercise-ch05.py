#!/usr/bin/env python3
"""Isolated mutations for ch05, with bounded QEMU and real GDB evidence."""
import argparse
import json
import os
from pathlib import Path
import re
import shutil
import socket
import subprocess
import tempfile
import time

ROOT = Path(__file__).resolve().parents[1]
LOGS = ROOT / 'docs/ch05-logs'
TARGET = 'riscv64gc-unknown-none-elf'

def edit(path, old, new):
    src = path.read_text()
    assert old in src, (path, old)
    path.write_text(src.replace(old, new))

def copy_tree(parent, name):
    dst = parent / name
    shutil.copytree(ROOT, dst, ignore=shutil.ignore_patterns('.git', '.vscode', 'target', '__pycache__', 'ch05-logs', 'ch04-logs'))
    return dst

def build(dst, name, mode='release'):
    p = subprocess.run(['make', 'build', f'MODE={mode}'], cwd=dst, capture_output=True, timeout=240)
    (LOGS / f'{name}-build.log').write_bytes(p.stdout + p.stderr)
    assert p.returncode == 0, p.stderr.decode(errors='replace')

def qemu(dst, mode='release'):
    return ['qemu-system-riscv64', '-machine', 'virt', '-nographic', '-bios', 'default', '-kernel', str(dst / f'os/target/{TARGET}/{mode}/os.bin')]

def boot(dst, name, seconds=20, mode='release'):
    proc = subprocess.Popen(qemu(dst, mode), stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    timed_out = False
    try:
        data, _ = proc.communicate(timeout=seconds)
    except subprocess.TimeoutExpired:
        timed_out = True
        proc.kill()
        data, _ = proc.communicate()
    text = re.sub(r'\x1b\[[0-9;]*m', '', data.decode(errors='replace'))
    (LOGS / f'{name}.log').write_text(text + f'\nHOST: timed_out={timed_out}, returncode={proc.returncode}\n')
    return text, timed_out

def gdb(dst, name, commands, mode='release'):
    with socket.socket() as s:
        s.bind(('127.0.0.1', 0))
        port = s.getsockname()[1]
    with (LOGS / f'{name}-gdb-serial.log').open('wb') as serial:
        proc = subprocess.Popen(qemu(dst, mode) + ['-S', '-gdb', f'tcp:127.0.0.1:{port}'], stdout=serial, stderr=subprocess.STDOUT)
        try:
            time.sleep(.2)
            cmd = ['gdb', '-nx', '-batch', str(dst / f'os/target/{TARGET}/{mode}/os')]
            for c in ['set architecture riscv:rv64', 'set language c', f'target remote 127.0.0.1:{port}'] + commands + ['detach', 'quit']:
                cmd += ['-ex', c]
            p = subprocess.run(cmd, capture_output=True, timeout=30)
            text = (p.stdout + p.stderr).decode(errors='replace')
            (LOGS / f'{name}-gdb.log').write_text(text)
            assert p.returncode == 0, text
            return text
        finally:
            proc.kill()
            proc.wait()

def metrics(text):
    return {'wall_ms': dict(re.findall(r'\[([XY])\] 全部算完，总墙钟 (\d+) ms', text)),
            'stats': re.findall(r'统计 task=(\d+) preempt=(\d+) yield=(\d+)', text),
            'switch_lines': len(re.findall(r'switch \d+ ->', text))}

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--only', choices=['slices', 'infinite', 'bad-sepc', 'no-rearm', 'kernel-sie', 'solo'])
    a = ap.parse_args()
    LOGS.mkdir(parents=True, exist_ok=True)
    results = {}
    with tempfile.TemporaryDirectory(prefix='ch05-exercises-') as temp:
        parent = Path(temp)
        if a.only in (None, 'slices'):
            for hz in (1000, 10):
                name = f'hz-{hz}'
                dst = copy_tree(parent, name)
                edit(dst / 'os/src/timer.rs', 'TICKS_PER_SEC: usize = 100;', f'TICKS_PER_SEC: usize = {hz};')
                build(dst, name)
                text, timeout = boot(dst, name)
                assert not timeout and '[X] 全部算完' in text and '[Y] 全部算完' in text
                results[name] = metrics(text)
        if a.only in (None, 'solo'):
            dst = copy_tree(parent, 'solo')
            for src in (dst / 'user/src/bin').glob('*.rs'):
                if src.name != '04spin_x.rs':
                    src.unlink()
            build(dst, 'solo')
            text, timeout = boot(dst, 'solo')
            assert not timeout and '[X] 全部算完' in text
            results['solo'] = metrics(text)
        if a.only in (None, 'infinite'):
            dst = copy_tree(parent, 'infinite')
            (dst / 'user/src/bin/00hello_world.rs').write_text('''#![no_std]
#![no_main]
#[macro_use] extern crate user_lib;
#[no_mangle] pub fn main() -> i32 {
    println!("[死循环] loop forever, no yield");
    loop { core::hint::spin_loop(); }
}
''')
            build(dst, 'infinite')
            text, timeout = boot(dst, 'infinite', 3)
            assert timeout and '[死循环]' in text
            assert '全部执行完毕' not in text
            for c in 'ABC':
                assert f'[{c}] 四轮跑完' in text
            for c in 'XY':
                assert f'[{c}] 全部算完' in text
            results['infinite'] = metrics(text)
        if a.only in (None, 'bad-sepc'):
            dst = copy_tree(parent, 'bad-sepc')
            edit(dst / 'os/src/trap/mod.rs', '            crate::timer::set_next_trigger();', '            cx.sepc += 4; // deliberate exercise mutation\n            crate::timer::set_next_trigger();')
            build(dst, 'bad-sepc')
            text = gdb(dst, 'bad-sepc', [
                'break *trap_handler if $scause == 0x8000000000000005', 'continue',
                'set $frame=$a0', 'set $before=*(unsigned long*)($frame+264)',
                'printf "BEFORE frame=%lx sepc=%lx\\n", $frame, $before',
                'x/4i $before', 'disable 1', 'watch *(unsigned long*)($frame+264)', 'continue',
                'printf "AFTER sepc=%lx DELTA=%ld\\n", *(unsigned long*)($frame+264), *(unsigned long*)($frame+264)-$before',
            ])
            assert 'DELTA=4' in text, text
            text, timeout = boot(dst, 'bad-sepc', 3)
            results['bad-sepc'] = {'timed_out': timeout, **metrics(text)}
        if a.only in (None, 'no-rearm'):
            dst = copy_tree(parent, 'no-rearm')
            edit(dst / 'os/src/trap/mod.rs', '            crate::timer::set_next_trigger();', '            // deliberately no rearm')
            build(dst, 'no-rearm')
            text, timeout = boot(dst, 'no-rearm', 1)
            results['no-rearm'] = {'timed_out': timeout, **metrics(text)}
            # A level-triggered STIP may remain pending: do not assert textbook one-shot behavior.
            assert results['no-rearm']['switch_lines'] > 0
            g = gdb(dst, 'no-rearm', [
                'break *trap_handler if $scause == 0x8000000000000005', 'continue',
                'printf "TIMER1 sepc=%lx sip=%lx\\n", $sepc, $sip', 'continue',
                'printf "TIMER2 sepc=%lx sip=%lx\\n", $sepc, $sip',
            ])
            assert 'TIMER2' in g
        if a.only in (None, 'kernel-sie'):
            dst = copy_tree(parent, 'kernel-sie')
            edit(dst / 'os/src/task/mod.rs', '        let old = m.current;', '''        // Deliberately violate the single-hart non-preemptible-kernel invariant.
        unsafe { crate::csr::sstatus::write(crate::csr::sstatus::read() | crate::csr::sstatus_bits::SIE); }
        let until = crate::timer::get_time() + crate::timer::CLOCK_FREQ / 20;
        while crate::timer::get_time() < until { core::hint::spin_loop(); }
        let old = m.current;''')
            build(dst, 'kernel-sie')
            text = gdb(dst, 'kernel-sie', [
                'break *trap_handler if ($sstatus & 256) != 0 && $scause == 0x8000000000000005', 'continue',
                'printf "NESTED SPP=%ld SIE=%ld SPIE=%ld sepc=%lx sp=%lx sscratch=%lx\\n", ($sstatus >> 8)&1, ($sstatus >> 1)&1, ($sstatus >> 5)&1, $sepc, $sp, $sscratch',
                'bt 6',
            ])
            assert 'NESTED SPP=1' in text, text
            text, timeout = boot(dst, 'kernel-sie', 3)
            assert 'already borrowed' in text or 'already mutably borrowed' in text, text[-2000:]
            results['kernel-sie'] = {'timed_out': timeout, 'borrow_panic': True}
    path = LOGS / f'exercises-{a.only or "all"}.json'
    path.write_text(json.dumps(results, ensure_ascii=False, indent=2) + '\n')
    print(json.dumps(results, ensure_ascii=False, indent=2))

if __name__ == '__main__':
    main()
