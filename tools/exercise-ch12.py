#!/usr/bin/env python3
"""Chapter 12 controlled mutations: copies and dedicated disks ONLY in TMPDIR."""
import hashlib
import ch12_env  # noqa: F401
import json
import os
from pathlib import Path
import re
import runpy
import shutil
import subprocess
import tempfile
from typing import Any
ROOT=Path(__file__).resolve().parents[1]
boot=runpy.run_path(str(ROOT/'tools/verify-ch12.py'))['boot']
OUT=ROOT/'docs/ch12-evidence'
OUT.mkdir(parents=True,exist_ok=True)
SCRATCH=Path(tempfile.mkdtemp(prefix='ch12-exercises-',dir=os.environ['TMPDIR']))

def copy(name):
    dst=SCRATCH/name
    shutil.copytree(ROOT,dst,ignore=shutil.ignore_patterns('.git','.vscode','target','__pycache__','ch12-evidence','*.img'))
    return dst

def change(p,old,new):
    text=p.read_text(); assert old in text,(p,old)
    p.write_text(text.replace(old,new))

def build(root,name):
    p=subprocess.run(['make','build'],cwd=root,capture_output=True,text=True)
    (OUT/f'{name}-build.log').write_text(p.stdout+p.stderr)
    assert p.returncode==0,p.stdout+p.stderr
    return root/'os/target/riscv64gc-unknown-none-elf/release/os.bin'

def disk(root,name):
    d=SCRATCH/f'{name}.img'
    subprocess.run(['cargo','run','--quiet','--manifest-path',str(root/'easy-fs-fuse/Cargo.toml'),'--',str(d)],check=True)
    return d

def run(kernel,d,modern,name):
    text,timed,cmd=boot(kernel,d,modern,timeout=12)
    (OUT/f'{name}.log').write_text(text)
    counts=re.findall(r'第 (\d+) 次启动',text)
    return dict(timeout=timed,counters=counts,panic='[KERNEL PANIC]' in text,command=cmd)

def main():
    result: dict[str, Any]={'scratch':str(SCRATCH)}
    root=copy('no-sync')
    change(root/'os/src/block.rs','easy_fs::sync_all_blocks();','// mutation: omit explicit writeback')
    kernel=build(root,'no-sync'); d=disk(root,'no-sync')
    result['no-sync']=[run(kernel,d,True,f'no-sync-{i}') for i in (1,2)]
    result['no-sync-disk-counter']=int.from_bytes(d.read_bytes()[35*512:35*512+8],'little')
    assert [r['counters'] for r in result['no-sync']]==[['1'],['1']]
    assert result['no-sync-disk-counter']==0

    root=copy('cache1024')
    change(root/'easy-fs/src/lib.rs','pub const CACHE_LIMIT: usize = 16;','pub const CACHE_LIMIT: usize = 1024;')
    p=subprocess.run(['cargo','test','--manifest-path',str(root/'easy-fs/Cargo.toml'),'eviction_writes_dirty'],capture_output=True,text=True)
    (OUT/'cache1024.log').write_text(p.stdout+p.stderr)
    assert p.returncode != 0 and 'assertion' in p.stdout
    result['cache1024']={'returncode':p.returncode,'expected':'17 blocks cannot evict a 1024-entry cache; writes is 0, test expects 1'}

    root=copy('reverse-direction')
    change(root/'os/src/block.rs','flags: if write { NEXT } else { NEXT | WRITE },','flags: if write { NEXT | WRITE } else { NEXT },')
    kernel=build(root,'reverse-direction'); d=disk(root,'reverse-direction')
    backup=SCRATCH/'reverse-direction.backup.img'; shutil.copyfile(d,backup)
    before=hashlib.sha256(d.read_bytes()).hexdigest()
    result['reverse-direction']=run(kernel,d,True,'reverse-direction')
    result['reverse-direction']['disk_before']=before
    result['reverse-direction']['disk_after']=hashlib.sha256(d.read_bytes()).hexdigest()
    result['reverse-direction']['backup']=str(backup)
    assert not result['reverse-direction']['counters']

    root=copy('no-fences')
    change(root/'os/src/block.rs','dma_fence();','// mutation: no fence')
    kernel=build(root,'no-fences'); d=disk(root,'no-fences')
    result['no-fences']=[run(kernel,d,modern,f'no-fences-{i}') for i,modern in enumerate((False,True,False,True,False,True),1)]
    assert [r['counters'] for r in result['no-fences']]==[[str(i)] for i in range(1,7)]
    result['multi-device']='real MemDisk tests::multiple_devices_same_block (see host-test logs); key=(Arc device allocation identity, block_id), cache owns device Arc preventing pointer reuse'
    result['io-stats']='see final release/debug v1/v2 boot logs: counters count successful actual DMA requests, not cache accesses'
    (OUT/'exercises.json').write_text(json.dumps(result,ensure_ascii=False,indent=2))
    print(json.dumps(result,ensure_ascii=False,indent=2))
if __name__=='__main__': main()
