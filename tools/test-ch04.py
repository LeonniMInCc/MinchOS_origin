#!/usr/bin/env python3
"""真实 QEMU 端到端验收；make build 后运行，可指定 --mode debug。"""
import argparse
import pathlib
import re
import subprocess

ROOT = pathlib.Path(__file__).resolve().parents[1]

def validate(text):
    rounds = re.findall(r'\[([ABC])\] 第 (\d) 轮', text)
    assert rounds == [(c, str(i)) for i in range(4) for c in 'ABC'], rounds
    for c in 'ABC':
        assert f'[{c}] 四轮跑完，隔离完好' in text
    assert '跨任务槽指针被拒绝' in text
    assert '任务管理器就绪：8 个任务' in text
    loaded = re.findall(r'装载任务 (\d+)：base=(0x[0-9a-f]+), size=(\d+), ksp=(0x[0-9a-f]+), usp=(0x[0-9a-f]+)', text)
    assert len(loaded) == 8
    stacks = []
    for i, (task, base, size, ksp, usp) in enumerate(loaded):
        assert int(task) == i and int(base, 16) == 0x80400000 + i * 0x20000
        assert 0 < int(size) <= 0x20000
        k, u = int(ksp, 16), int(usp, 16)
        assert k % 16 == u % 16 == 0
        stacks += [(k + 272 - 8192, k + 272), (u - 8192, u)]
    assert all(b <= c for (_, b), (c, _) in zip(sorted(stacks), sorted(stacks)[1:]))
    exits = re.findall(r'任务 (\d+) 退出，退出码 (-?\d+)', text)
    assert exits == [(str(i), str(-1 if i in (6, 7) else 0)) for i in (0, 4, 5, 6, 7, 1, 2, 3)], exits
    switches = re.findall(r'switch (\d+) -> (\d+) \(#(\d+) ', text)
    assert len(switches) == 19 and [int(n) for _, _, n in switches] == list(range(1, 20))
    assert text.index('任务 7 退出，退出码 -1') < text.index('[A] 第 1 轮')
    for n in (10000, 20000, 30000):
        assert f'3^{n} mod 998244353 = {pow(3, n, 998244353)}' in text
    assert text.index('[C] 第 0 轮') < text.index('3^10000') < text.index('3^30000') < text.index('[A] 第 1 轮')
    assert '非法指令' in text and '访存出错' in text and '被内核拒绝了' in text
    assert '总切换次数：19' in text  # 不含启动；12 yields + 7 exits
    assert '全部执行完毕，关机' in text
    for bad in ('PANIC', 'panicked', '说明内核没拦住我', '说明写成功了', '内核居然照做了'):
        assert bad not in text, bad
    clocks = re.search(r'clock: (\d+) -> (\d+) ms', text)
    assert clocks and 0 < int(clocks[1]) < int(clocks[2]), clocks

def main():
    p = argparse.ArgumentParser()
    p.add_argument('--mode', choices=['release', 'debug'], default='release')
    p.add_argument('--log', default=None)
    a = p.parse_args()
    cmd = ['qemu-system-riscv64', '-machine', 'virt', '-nographic', '-bios', 'default', '-kernel', str(ROOT / f'os/target/riscv64gc-unknown-none-elf/{a.mode}/os.bin')]
    result = subprocess.run(cmd, capture_output=True, timeout=20)
    text = re.sub(r'\x1b\[[0-9;]*m', '', (result.stdout + result.stderr).decode(errors='replace'))
    log = ROOT / (a.log or f'docs/ch04-logs/{a.mode}.log')
    log.parent.mkdir(parents=True, exist_ok=True)
    log.write_text(text)
    assert result.returncode == 0, result.returncode
    validate(text)
    print(f'PASS {a.mode}: 8 tasks, ABC x4, 19 switches, faults, power, clock')

if __name__ == '__main__':
    main()
