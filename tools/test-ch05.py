#!/usr/bin/env python3
"""QEMU behavioral acceptance; no exact timing/ordering assumptions across hosts."""
import argparse
import pathlib
import re
import subprocess

ROOT = pathlib.Path(__file__).resolve().parents[1]

def validate(text):
    stats = re.findall(r'统计 task=(\d+) preempt=(\d+) yield=(\d+)', text)
    assert stats, 'missing preemption/yield accounting'
    by_id = {int(i): (int(p), int(y)) for i, p, y in stats}
    assert len(stats) == 10 and set(by_id) == set(range(10)), stats
    exits = dict((int(i), int(code)) for i, code in re.findall(r'任务 (\d+) 退出，退出码 (-?\d+)', text))
    assert exits == {i: (-1 if i in (8, 9) else 0) for i in range(10)}, exits
    loaded = re.findall(r'装载任务 (\d+)：base=(0x[0-9a-f]+), size=(\d+), ksp=(0x[0-9a-f]+), usp=(0x[0-9a-f]+)', text)
    assert len(loaded) == 10
    for i, (task, base, size, ksp, usp) in enumerate(loaded):
        assert int(task) == i and int(base, 16) == 0x80400000 + i * 0x20000
        assert 0 < int(size) <= 0x20000
        assert int(ksp, 16) % 16 == int(usp, 16) % 16 == 0
    switches = re.findall(r'switch \d+ -> \d+ \(#(\d+) ', text)
    assert [int(n) for n in switches] == list(range(1, len(switches) + 1))
    assert f'总切换次数：{len(switches)}' in text
    assert sum(p for p, y in by_id.values()) > 0
    assert sum(y for p, y in by_id.values()) >= 12
    for c in 'ABC':
        assert re.findall(rf'\[{c}\] 第 (\d) 轮', text) == list('0123')
        assert f'[{c}] 四轮跑完，隔离完好' in text
    for c, task in [('X', 4), ('Y', 5)]:
        chunks = re.findall(rf'\[{c}\] 第 (\d) 段算完，墙钟 (\d+) ms', text)
        assert [i for i, ms in chunks] == list('012345'), chunks
        assert all(int(ms) > 0 for i, ms in chunks)
        assert text.count(f'[{c}] checksum OK') == 6
        assert f'[{c}] 全部算完，总墙钟' in text
        assert by_id[task][0] > 0 and by_id[task][1] == 0
    assert text.index('[Y] 开始') < text.index('[X] 全部算完')
    assert '[计时] 忙等' in text
    assert '跨任务槽指针被拒绝' in text
    assert '非法指令' in text and '访存出错' in text
    assert '全部执行完毕，关机' in text
    for bad in ('PANIC', 'panicked', '说明内核没拦住我', '说明写成功了'):
        assert bad not in text, bad
    assert 'timer: hz=100 slice_ticks=100000 STIE=1 SIE=0' in text

def main():
    p = argparse.ArgumentParser()
    p.add_argument('--mode', choices=['debug', 'release'], default='release')
    p.add_argument('--log')
    a = p.parse_args()
    cmd = ['qemu-system-riscv64', '-machine', 'virt', '-nographic', '-bios', 'default', '-kernel', str(ROOT / f'os/target/riscv64gc-unknown-none-elf/{a.mode}/os.bin')]
    result = subprocess.run(cmd, capture_output=True, timeout=60)
    text = re.sub(r'\x1b\[[0-9;]*m', '', (result.stdout + result.stderr).decode(errors='replace'))
    log = ROOT / (a.log or f'docs/ch05-logs/{a.mode}.log')
    log.parent.mkdir(parents=True, exist_ok=True)
    log.write_text(text)
    assert result.returncode == 0, result.returncode
    validate(text)
    print(f'PASS {a.mode}: timer preemption, non-yield X/Y, counters, ABC, pointer rejection, faults, shutdown')

if __name__ == '__main__':
    main()
