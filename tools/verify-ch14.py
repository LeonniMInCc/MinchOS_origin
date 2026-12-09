#!/usr/bin/env python3
"""Chapter 14 end-to-end acceptance; all disks are dedicated scratch artifacts."""
from ch14_guest import Guest, ROOT, assert_clean
from ch13_image import Image
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import time

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--mode', default='release', choices=['release', 'debug'])
    ap.add_argument('--out', type=Path, default=ROOT/'docs/ch14-evidence')
    args = ap.parse_args()
    out=args.out
    out.mkdir(parents=True, exist_ok=True)
    work=Path(tempfile.mkdtemp(prefix='ch14-verify-',dir=os.environ['TMPDIR']))
    build=subprocess.run(['make','build',f'MODE={args.mode}',f'FS_IMG={work/"build.img"}'],
                         cwd=ROOT,capture_output=True,text=True)
    (out/f'build-{args.mode}.log').write_text(build.stdout+build.stderr)
    assert build.returncode==0, build.stdout+build.stderr
    assert 'warning:' not in build.stderr
    kernel=ROOT/f'os/target/riscv64gc-unknown-none-elf/{args.mode}/os.bin'
    user=ROOT/f'user/target/riscv64gc-unknown-none-elf/{args.mode}'
    summary={'mode':args.mode,'kernel_sha256':hashlib.sha256(kernel.read_bytes()).hexdigest(),
             'work':str(work),'runs':[]}
    for modern in (False,True):
        version=2 if modern else 1
        disk=work/f'v{version}.img'
        subprocess.run(['cargo','run','--quiet','--manifest-path',str(ROOT/'easy-fs-fuse/Cargo.toml'),
                        '--',str(disk),str(user)],check=True,cwd=ROOT)
        g=Guest(kernel,disk,modern)
        try:
            g.until('ccnuos> ')
            commands=[
                ('waitcheck','[waitcheck] PASS'),('waitargs','[waitargs] PASS'),
                ('synccheck','[synccheck] PASS'),('bargcheck','[bargcheck] PASS'),
                ('19philosophers','位哲学家都吃完了，没有人饿死'),
                ('20semaphore','[semaphore] PASS'),('21condvar','[condvar] PASS'),
                ('rwcheck','[rwcheck] PASS'),('trysem','[trysem] PASS'),
                ('11forktest','[fork] 父进程回收了 pid'),
                ('15pipetest','[管道·子] 读到 EOF'),('fscheck','crosspage listdir PASS'),
                ('17write','write: 往'),('16cat','cat: 共'),
                ('12words | 13upper > ch14-pipe.txt',None),
                ('08bad_instruction',None),('09bad_address',None),
                ('10bad_kernel_write',None),('00hello_world','现在我要 exit(0)')]
            for command,marker in commands:
                start=len(g.data)
                g.send(command+'\n')
                g.until('ccnuos> ')
                if marker: assert marker in g.data[start:].decode(errors='replace'), command
            g.send('uartcheck\n')
            g.until('[uartcheck] READY for 200 bytes')
            deadline=time.monotonic()+.2
            while time.monotonic()<deadline: g.pump()
            g.send(bytes(65+i%26 for i in range(200)))
            g.until('ccnuos> ')
            assert '[uartcheck] PASS' in g.text
            # Six commands written in one syscall, no byte/line pacing.
            burst='help\n18ls\n12words | 13upper | 14wc\n20semaphore\n19philosophers\nexit\n'
            g.send(burst)
            g.finish()
            assert_clean(g)
            assert g.text.count('5 个进程顺序执行完毕。')==2
            assert g.text.count('5 位哲学家都吃完了，没有人饿死。')==2
            assert '行，' in g.text
            counts=re.search(r'调度计数：yield=(\d+) preempt=(\d+) block=(\d+) wake=(\d+) idle_wfi=(\d+) external_claim=(\d+) rx=(\d+) dropped=(\d+)',g.text)
            assert counts, g.text[-1500:]
            stats=list(map(int,counts.groups()))
            assert stats[2]==stats[3] and stats[4]>0 and stats[5]>0 and stats[7]==0
            meals=re.findall(r'哲学家 (\d) 第 (\d) 轮：拿到叉子 (\d) 和 (\d)',g.text)
            assert len(meals)==30 and all(int(a)<int(b) for _,_,a,b in meals)
            files=Image(disk).files()
            assert files['sync-counter']==(80).to_bytes(4,'little')
            assert files['sem-order']==b'01234' and files['cv-state']==bytes([5,1,5])
            assert files['rw-order']==b'WR' and files['barg-state']==b'\0'
            assert files['ch14-pipe.txt']==b'HELLO FROM CCNUOS\nPIPES CONNECT PROCESSES\nEVERYTHING IS A FILE\n'
            assert int.from_bytes(files['bootcount'],'little')==1
            summary['runs'].append({'version':version,'normal_exit':g.p.returncode,'stats':stats,
                                    'commands':len(commands),'meal_records':len(meals),'burst_bytes':len(burst)})
        finally:
            g.close()
            (out/f'{args.mode}-v{version}-normal.log').write_text(g.text)
        # A new boot reads the exact bytes from disk, after old caches disappeared.
        g=Guest(kernel,disk,modern)
        try:
            g.until('ccnuos> ');g.send('16cat\n18ls\nexit\n');g.finish();assert_clean(g)
            again=Image(disk).files()
            for name in ('sync-counter','sem-order','cv-state','rw-order','barg-state','readme.txt','ch14-pipe.txt'):
                assert again[name]==files[name],name
            assert int.from_bytes(again['bootcount'],'little')==2
        finally:
            g.close()
            (out/f'{args.mode}-v{version}-reboot.log').write_text(g.text)
        # Intentional deadlock: error shutdown, never a normal completion or leak assertion.
        g=Guest(kernel,disk,modern)
        try:
            g.until('ccnuos> ');g.send('22deadlock\n');g.finish()
            # OpenSBI syscon-poweroff may map SRST failure reason to host exit 0.
            # debug-ch14.py separately captures a1=1 at the real SRST ecall.
            assert not g.timed_out and g.p.returncode in (0, 1)
            assert '死锁：就绪队列已空，但还有 8 个进程阻塞' in g.text,g.text[-2500:]
            assert '全部进程执行完毕' not in g.text and '居然吃上了' not in g.text
            assert '[KERNEL PANIC]' not in g.text and '[用户程序 panic]' not in g.text
            summary['runs'][-1]['deadlock_exit']=g.p.returncode
        finally:
            g.close()
            (out/f'{args.mode}-v{version}-deadlock.log').write_text(g.text)
        print(args.mode,'v'+str(version),'normal + UART burst + reboot + deadlock PASS',flush=True)
    (out/f'{args.mode}-summary.json').write_text(json.dumps(summary,indent=2,ensure_ascii=False))
if __name__=='__main__':
    main()