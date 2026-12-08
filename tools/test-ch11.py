#!/usr/bin/env python3
"""Real guest assertions; a missing syscall must fail before implementation."""
import argparse, importlib.util, os
from pathlib import Path
ROOT=Path(__file__).resolve().parents[1]
os.environ['PATH']=str(Path.home()/'.local/share/minchos-tools/bin')+os.pathsep+os.environ['PATH']
spec=importlib.util.spec_from_file_location('ch10',ROOT/'tools/test-ch10.py')
assert spec and spec.loader
m=importlib.util.module_from_spec(spec);spec.loader.exec_module(m)
Guest=m.Guest
if __name__=='__main__':
    p=argparse.ArgumentParser();p.add_argument('--mode',default='release');a=p.parse_args()
    e=ROOT/'docs/ch11-evidence';e.mkdir(exist_ok=True)
    g=Guest(a.mode)
    try:
        g.until('ccnuos> ')
        assert 'PIPE CHECK PASS' in g.command('pipecheck')
        assert '共 52 字节' in g.command('15pipetest')
        assert '3 行，63 字节' in g.command('12words | 13upper | 14wc')
        assert 'HELLO FROM CCNUOS' in g.command('12words | 13upper')
        for command in ['nosuchprogram | 14wc','12words | nosuchprogram','12words | nosuchprogram | 14wc']:
            assert 'pipeline exec failed' in g.command(command)
            assert 'U 态' in g.command('00hello_world')
        assert 'invalid pipeline' in g.command('12words || 14wc')
        assert 'invalid pipeline' in g.command('|14wc')
        for fault in ['08bad_instruction','09bad_address','10bad_kernel_write']:
            assert 'code=-1' in g.command(fault)
            assert '3 行，63 字节' in g.command('12words | 13upper | 14wc')
        g.send('pipebench\r'); assert 'PIPE BENCH PASS' in g.until('ccnuos> ',timeout=180)
        g.send('exit\r');g.until('堆元数据也与启动基线完全一致，无泄漏');g.p.wait(timeout=10)
        assert g.p.returncode==0
        assert b'PANIC' not in g.data
        print('ch11 guest PASS')
    finally:
        g.close();(e/(a.mode+'.log')).write_bytes(g.data)
