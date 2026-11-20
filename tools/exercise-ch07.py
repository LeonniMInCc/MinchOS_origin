#!/usr/bin/env python3
"""Five chapter mutations in scratch copies only; preserve real serial/GDB logs."""
import argparse
import difflib
import json
import os
from pathlib import Path
import re
import shutil
import socket
import struct
import subprocess
import tempfile

ROOT=Path(__file__).resolve().parents[1]
LOGS=ROOT/'docs/ch07-logs'

def copy_case(name):
    path=Path(tempfile.mkdtemp(prefix=f'ch07-{name}-',dir=os.environ['TMPDIR']))
    shutil.copytree(ROOT,path,dirs_exist_ok=True,ignore=shutil.ignore_patterns('.git','.vscode','target','__pycache__','ch07-logs'))
    return path

def change(root,path,old,new):
    file=root/path
    text=file.read_text()
    assert old in text, (path,old)
    after=text.replace(old,new)
    file.write_text(after)
    return ''.join(difflib.unified_diff(text.splitlines(True),after.splitlines(True),fromfile=path,tofile=path))

def command(root,args,name,timeout=180):
    run=subprocess.run(args,cwd=root,stdout=subprocess.PIPE,stderr=subprocess.STDOUT,timeout=timeout)
    (LOGS/f'{name}.log').write_bytes(run.stdout)
    assert run.returncode==0,run.stdout.decode(errors='replace')
    return run.stdout.decode(errors='replace')

def qemu(root):
    return ['qemu-system-riscv64','-machine','virt','-m','128M','-nographic','-bios','default','-kernel',str(root/'os/target/riscv64gc-unknown-none-elf/release/os.bin')]

def gdb_fault(root,name):
    with socket.socket() as s:
        s.bind(('127.0.0.1',0)); port=s.getsockname()[1]
    with (LOGS/f'{name}-qemu.log').open('wb') as log:
        proc=subprocess.Popen(qemu(root)+['-S','-gdb',f'tcp:127.0.0.1:{port}'],stdout=log,stderr=subprocess.STDOUT)
        try:
            # GDB retries connection; hardware break at entry before handler uses stack.
            args=['gdb','-nx','-q','-batch',str(root/'os/target/riscv64gc-unknown-none-elf/release/os')]
            for cmd in ['set architecture riscv:rv64','set tcp connect-timeout 10','set tcp auto-retry on',f'target remote 127.0.0.1:{port}','hbreak *__kernel_trap','continue','info registers pc sp scause stval sepc satp sstatus','x/i $sepc','p/x &sbss','p/x &sbss_with_stack','detach']:
                args+=['-ex',cmd]
            text=command(root,args,f'{name}-gdb',30)
            assert 'Breakpoint 1' in text and 'scause' in text
            return text
        finally:
            proc.terminate()
            try: proc.wait(timeout=5)
            except subprocess.TimeoutExpired: proc.kill(); proc.wait()

def main():
    p=argparse.ArgumentParser(); p.add_argument('--only',choices=['text-rwx','text-rx','boot-stack','no-sfence','sum-off','malicious-elf']); a=p.parse_args()
    LOGS.mkdir(exist_ok=True)
    results=[]
    for name in ([a.only] if a.only else ['text-rwx','text-rx','boot-stack','no-sfence','sum-off','malicious-elf']):
        root=copy_case(name); diff=''
        if name.startswith('text-'):
            diff+=change(root,'os/src/main.rs','    loader::load_apps();','    unsafe { (0x80200000 as *mut u8).write_volatile(0); }\n    info!("EXERCISE text write completed");\n    loader::load_apps();')
            if name=='text-rwx':
                diff+=change(root,'os/src/mm/memory_set.rs','sym!(etext), r | x','sym!(etext), r | w | x')
        elif name=='boot-stack':
            diff+=change(root,'os/src/mm/memory_set.rs','sbss_with_stack','sbss')
        elif name=='no-sfence':
            diff+=change(root,'os/src/mm/memory_set.rs','core::arch::asm!("sfence.vma", options(nostack));','// EXERCISE: deliberately omit sfence.vma')
        elif name=='sum-off':
            diff+=change(root,'os/src/mm/memory_set.rs','sstatus::read() | sstatus_bits::SUM','sstatus::read() & !sstatus_bits::SUM')
            diff+=change(root,'os/src/mm/memory_set.rs','assert_ne!(sstatus::read() & sstatus_bits::SUM, 0);','assert_eq!(sstatus::read() & sstatus_bits::SUM, 0);')
        elif name=='malicious-elf':
            # Scratch build mutates a data segment in the LAST embedded ELF, after
            # loading bytes but before parsing; manifest/cache production stays intact.
            diff+=change(root,'os/src/loader.rs','    ElfFile::parse(app_elf_bytes(app_id))','''    let original = app_elf_bytes(app_id);
    let bytes = if app_id == num_app() - 1 {
        let mut bad = original.to_vec();
        let phoff = u64::from_le_bytes(bad[32..40].try_into().unwrap()) as usize;
        let off = phoff + 56 + 16;
        bad[off..off+8].copy_from_slice(&0x80200000u64.to_le_bytes());
        alloc::boxed::Box::leak(bad.into_boxed_slice())
    } else { original };
    ElfFile::parse(bytes)''')
        (LOGS/f'{name}.patch').write_text(diff)
        command(root,['make','build'],f'{name}-build')
        if name=='boot-stack':
            text=gdb_fault(root,name)
            assert re.search(r'scause\s+0x[ df]',text) or '0xd' in text or '0xf' in text
            outcome='First trap captured in GDB before handler stack access; see exact sepc/stval/sp.'
        else:
            text=command(root,qemu(root),f'{name}-qemu',60)
            if name=='text-rwx':
                assert 'EXERCISE text write completed' in text and '全部执行完毕' in text
            elif name=='text-rx':
                assert 'scause=0xf' in text and 'stval=0x80200000' in text and 'EXERCISE text write completed' not in text
            elif name=='no-sfence':
                assert '全部执行完毕' in text and '[KERNEL PANIC]' not in text
            elif name=='sum-off':
                assert 'scause=0xf' in text and 'stval=0x80800000' in text
                gdb_fault(root,name)
            elif name=='malicious-elf':
                assert 'ELF rejected before copying: app 10: segment outside slot' in text
                assert '  [0] 2 个段' not in text
            outcome='Assertions on actual guest output passed'
        results.append({'case':name,'scratch':str(root),'outcome':outcome})
        (LOGS/'exercises.json').write_text(json.dumps(results,indent=2)+'\n')
        print(name,'PASS',root,flush=True)

if __name__=='__main__': main()
