#!/usr/bin/env python3
"""Verify the capture path uses an unpaced burst and preserves timeout failures."""
import ch12_env  # noqa: F401
import os
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT=Path(__file__).resolve().parents[1]
OUT=ROOT/'docs/ch14-evidence'

def main():
    work=Path(tempfile.mkdtemp(prefix='ch14-demo-',dir=os.environ['TMPDIR']))
    disk=work/'demo.img'
    subprocess.run(['cargo','run','--quiet','--manifest-path',str(ROOT/'easy-fs-fuse/Cargo.toml'),
                    '--',str(disk),str(ROOT/'user/target/riscv64gc-unknown-none-elf/release')],check=True)
    qemu=['qemu-system-riscv64','-machine','virt','-nographic','-bios','default',
          '-kernel',str(ROOT/'os/target/riscv64gc-unknown-none-elf/release/os.bin'),
          '-global','virtio-mmio.force-legacy=false',
          '-drive',f'file={disk},if=none,format=raw,id=lab','-device','virtio-blk-device,drive=lab']
    env=dict(os.environ,CCNUOS_INPUT=str(ROOT/'tools/demo-input.txt'),CCNUOS_TIMEOUT='30')
    result=subprocess.run(['bash','tools/capture.sh',str(OUT/'demo.log'),*qemu],
                          cwd=ROOT,env=env,capture_output=True,text=True)
    (OUT/'capture.log').write_text(result.stdout+result.stderr)
    result.check_returncode()
    text=(OUT/'demo.log').read_text()
    for marker in ('位哲学家都吃完了','[semaphore] PASS','[condvar] PASS','[rwcheck] PASS',
                   '[trysem] PASS','无泄漏','差值 0 B','dropped=0'):
        assert marker in text,marker
    assert '[KERNEL PANIC]' not in text and '[用户程序 panic]' not in text
    subprocess.run(['python3','tools/ansi2html.py',str(OUT/'demo.log'),str(OUT/'demo.html')],
                   cwd=ROOT,check=True)
    env=dict(os.environ,CCNUOS_TIMEOUT='.1')
    env.pop('CCNUOS_INPUT',None)
    timed=subprocess.run(['bash','tools/capture.sh',str(work/'timeout.log'),sys.executable,
                          '-c','import time; time.sleep(2)'],cwd=ROOT,env=env,capture_output=True,text=True)
    assert timed.returncode==124, timed
    failed=subprocess.run(['bash','tools/capture.sh',str(work/'failure.log'),sys.executable,
                           '-c','raise SystemExit(7)'],cwd=ROOT,env=env,capture_output=True,text=True)
    assert failed.returncode==7,failed
    print('demo: burst output verified; capture timeout=124, child exit=7 preserved')

if __name__=='__main__':main()
