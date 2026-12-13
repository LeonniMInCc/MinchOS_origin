#!/usr/bin/env python3
"""Prompt-synchronized real QEMU serial acceptance (paced UART input)."""
import argparse, os, select, subprocess, time
from pathlib import Path
ROOT=Path(__file__).resolve().parents[1]
class Guest:
    def __init__(self, mode='release'):
        self.p=subprocess.Popen(['qemu-system-riscv64','-machine','virt','-m','128M','-nographic','-bios','default','-kernel',str(ROOT/f'os/target/riscv64gc-unknown-none-elf/{mode}/os.bin')],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.STDOUT)
        assert self.p.stdin is not None and self.p.stdout is not None
        self.data=b''; self.pos=0
    def until(self, marker, timeout=20):
        marker=marker.encode(); deadline=time.monotonic()+timeout
        while marker not in self.data[self.pos:]:
            if time.monotonic()>deadline: raise AssertionError('timeout waiting for '+repr(marker)+'\n'+self.data[-3000:].decode(errors='replace'))
            if select.select([self.p.stdout],[],[],.1)[0]:
                chunk=os.read(self.p.stdout.fileno(),65536)
                if not chunk: raise AssertionError('guest exited before '+repr(marker))
                self.data+=chunk
        end=self.data.index(marker,self.pos)+len(marker)
        result=self.data[self.pos:end].decode(errors='replace'); self.pos=end; return result
    def send(self,text,pace=.015):
        for b in text.encode():
            self.p.stdin.write(bytes([b])); self.p.stdin.flush(); time.sleep(pace)
    def command(self, text):
        self.send(text+'\r'); return self.until('ccnuos> ')
    def close(self):
        if self.p.poll() is None: self.p.kill()
        rest=self.p.communicate(timeout=5)[0]; self.data+=rest

def main():
    parser=argparse.ArgumentParser(); parser.add_argument('--mode',default='release'); a=parser.parse_args()
    e=ROOT/'docs/ch10-evidence'; e.mkdir(exist_ok=True)
    g=Guest(a.mode)
    try:
        g.until('ccnuos> ')
        g.send('fdcheck\r'); g.until('FD VALIDATION READY'); g.send('K')
        output=g.until('FD INPUT READY')
        if 'FD SIBLING scheduled while stdin empty' not in output:
            g.until('FD SIBLING scheduled while stdin empty')
        g.send('\x00'); assert 'FD CHECK PASS' in g.until('ccnuos> ')
        help_output=g.command('help')
        assert help_output.startswith('help\r\n'), 'timer logs must not corrupt shell editing'
        assert '00hello_world' in help_output
        assert '00hello_world' in g.command('\x1b[A')
        assert '找不到命令' not in g.command('\x1b[A\x1b[B')
        assert 'U 态' in g.command('00hello_world')
        assert 'U 态' in g.command('00hello_world > stdout')
        assert 'unsupported redirect' in g.command('00hello_world > disk.txt')
        assert '回收了 pid' in g.command('11forktest')
        for fault in ['08bad_instruction','09bad_address','10bad_kernel_write']:
            assert 'code=-1' in g.command(fault)
            assert 'U 态' in g.command('00hello_world')
        listing = g.command('18ls')
        names = sorted(p.stem for p in (ROOT / 'user/src/bin').glob('*.rs'))
        assert [line for line in listing.splitlines()[1:] if line in names] == names
        assert f'共 {len(names)} 个文件（内嵌用户程序）' in listing
        assert '退出码 0' in listing
        assert '退出码 127' in g.command('nosuchprogram')
        assert 'U 态' in g.command('00hello_world')
        assert '00hello_world' in g.command('helx\x08p')
        assert '00hello_world' in g.command('helx\x7fp')
        g.command(''); g.command('   '); g.command('\x08\x7f')
        g.send('help\n'); assert '00hello_world' in g.until('ccnuos> ')
        g.send('help\r\n'); assert '00hello_world' in g.until('ccnuos> ')
        assert '00hello_world' in g.command('\x1b[Zhelp')
        assert '退出码 127' in g.command('x'*256)
        assert 'command too long' in g.command('x'*257)
        help_output=g.command('help')
        assert help_output.startswith('help\r\n'), 'timer logs must not corrupt shell editing'
        assert '00hello_world' in help_output
        import re
        first=g.command('00hello_world'); second=g.command('00hello_world')
        a_pid=re.search(r'\[(\d+)\] 退出码 0',first); b_pid=re.search(r'\[(\d+)\] 退出码 0',second)
        assert a_pid and b_pid and a_pid.group(1)==b_pid.group(1)
        assert 'background pid=' in g.command('00hello_world &')
        time.sleep(.2)
        assert 'background reaped pid=' in g.command('help')
        assert 'background pid=' in g.command('04spin_x &')
        g.send('exit\r'); g.until('堆元数据也与启动基线完全一致，无泄漏'); g.p.wait(timeout=10)
        assert g.p.returncode==0
        assert b'PANIC' not in g.data
        assert b'shutdown reaped pid=' in g.data
        assert b'PID audit: live=0' in g.data
        assert b'process frame audit:' in g.data
        assert '堆元数据也与启动基线完全一致，无泄漏'.encode() in g.data
        assert '退出码 77'.encode() in g.data  # adopted orphan from forktest
        print('ch10 shell acceptance PASS')
    finally:
        g.close(); (e/(a.mode+'.log')).write_bytes(g.data)
if __name__=='__main__': main()
