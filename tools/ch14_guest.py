"""Unpaced QEMU serial transport with bounded reads and real exit codes."""
import ch12_env  # noqa: F401
import os
from pathlib import Path
import select
import subprocess
import time

ROOT = Path(__file__).resolve().parents[1]

class Guest:
    def __init__(self, kernel, disk, modern=True, extra=()):
        self.command = ['qemu-system-riscv64', '-machine', 'virt', '-nographic',
                        '-bios', 'default', '-kernel', str(kernel), '-global',
                        f'virtio-mmio.force-legacy={"false" if modern else "true"}',
                        '-drive', f'file={disk},if=none,format=raw,id=lab',
                        '-device', 'virtio-blk-device,drive=lab', *extra]
        self.p = subprocess.Popen(self.command, stdin=subprocess.PIPE,
                                  stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        self.data = bytearray()
        self.cursor = 0
        self.timed_out = False

    def pump(self, seconds=.05):
        assert self.p.stdout is not None
        ready, _, _ = select.select([self.p.stdout], [], [], seconds)
        if ready:
            self.data.extend(os.read(self.p.stdout.fileno(), 65536))

    def until(self, marker, timeout=30):
        marker = marker.encode() if isinstance(marker, str) else marker
        end = time.monotonic() + timeout
        while True:
            pos = self.data.find(marker, self.cursor)
            if pos >= 0:
                self.cursor = pos + len(marker)
                return
            if self.p.poll() is not None or time.monotonic() >= end:
                raise AssertionError(f"missing {marker!r}; exit={self.p.poll()}; log={self.text[-3000:]}")
            self.pump()

    def send(self, data):
        assert self.p.stdin is not None
        self.p.stdin.write(data.encode() if isinstance(data, str) else data)
        self.p.stdin.flush()

    def finish(self, timeout=30):
        end = time.monotonic() + timeout
        while self.p.poll() is None and time.monotonic() < end:
            self.pump()
        if self.p.poll() is None:
            self.timed_out = True
            self.p.kill()
        rest, _ = self.p.communicate()
        self.data.extend(rest)
        return self.p.returncode

    @property
    def text(self):
        return self.data.decode(errors='replace')

    def close(self):
        if self.p.poll() is None:
            self.p.kill()
        self.p.wait()

def assert_clean(g):
    assert not g.timed_out and g.p.returncode == 0, g.text[-3000:]
    for bad in ('[KERNEL PANIC]', '[用户程序 panic]', '串口输入缓冲区溢出',
                '说明内核没拦住我', '说明写成功了', '说明内存隔离没生效'):
        assert bad not in g.text, bad + g.text[-3000:]
    assert '无泄漏' in g.text and '差值 0 B' in g.text, g.text[-3000:]
