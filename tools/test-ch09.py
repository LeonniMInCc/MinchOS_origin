#!/usr/bin/env python3
"""Behavioral acceptance assertions over real QEMU serial output."""
import re
import sys
from pathlib import Path
text = re.sub(r'\x1b\[[0-9;]*m', '', Path(sys.argv[1]).read_text())
assert '[KERNEL PANIC]' not in text and '[用户程序 panic]' not in text
assert 'exec malformed ELF transaction PASS' in text
m = re.search(r'process frame audit: before=(\d+) after=(\d+)', text)
assert m and m[1] == m[2], 'frame baseline mismatch'
parent = re.search(r'父进程 pid=(\d+)，fork 返回 (\d+)', text)
child = re.search(r'子进程 pid=(\d+)，fork 返回 0，把 MARK @ (0x[0-9a-f]+) 改成 0xbeef', text)
retained = re.search(r'父进程的 MARK @ (0x[0-9a-f]+) 仍是 0xf00d', text)
assert parent and child and retained
assert parent[2] == child[1] and parent[1] != child[1]
assert child[2] == retained[1]
assert f'父进程回收了 pid {child[1]}，退出码 42' in text
for marker in ['initproc 已创建，pid = 0', '[fork] 父进程回收了 pid', '退出码 42', 'MARK isolation PASS', 'exec rejection PASS', 'wait validation PASS', 'WNOHANG PASS', 'PID reuse PASS', 'orphan reaped PASS', '完全一致，无泄漏', 'PID audit: live=0']:
    assert marker in text, f'missing behavioral result: {marker}'
print('chapter9 runtime acceptance PASS')
