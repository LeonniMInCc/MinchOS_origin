#!/usr/bin/env python3
"""Behavioral end-to-end acceptance; takes an actual QEMU serial log."""
import re
import sys
from pathlib import Path
text = Path(sys.argv[1]).read_text()
assert '用户态 0xfffffffffffff000（跳板页）' in text, 'missing trampoline'
assert '[KERNEL PANIC]' not in text
assert '全部执行完毕' in text
assert '无泄漏' in text
marks = {}
for name, va, ppn in re.findall(r'ISOLATION ([ABC]) va=(0x[0-9a-f]+) ppn=(0x[0-9a-f]+)', text):
    marks[name] = (int(va,16), int(ppn,16))
assert len(marks) == 3, marks
assert len({x[0] for x in marks.values()}) == 1, marks
assert len({x[1] for x in marks.values()}) == 3, marks
for name in 'ABC':
    assert f'[{name}] 四轮跑完' in text
assert 'PREEMPT task=4' in text and 'PREEMPT task=5' in text
assert 'StorePageFault，地址 0x80200000' in text
assert 'COPY protection PASS' in text
assert 'USER copy boundary tests PASS' in text
assert 'GUARDS and supervisor mappings PASS' in text
for name, initial, multiplier in [('X', 1, 3), ('Y', 2, 5)]:
    found = re.search(rf'\[{name}\] 全部算完[^\n]*acc = (\d+)', text)
    assert found, name
    assert int(found[1]) == initial * pow(multiplier, 5_000_000 * 6, 998_244_353) % 998_244_353, found[0]
for name, magic in [('A','aaaa'), ('B','bbbb'), ('C','cccc')]:
    rounds = re.findall(rf'\[{name}\] 第 (\d) 轮：MARK @ (0x[0-9a-f]+) = 0x{magic}', text)
    assert [int(x[0]) for x in rounds] == list(range(4)), rounds
assert len(set(re.findall(r'REAP task=(\d+)', text))) == 11
frames = re.findall(r'TASK (\d+) satp=(0x[0-9a-f]+) page_table_frames=(\d+) context_pa=(0x[0-9a-f]+)', text)
assert len(frames) == 11
assert len({x[1] for x in frames}) == len({x[3] for x in frames}) == 11
print('ch08 runtime PASS: isolation, preemption, guards, copies, recovery')
