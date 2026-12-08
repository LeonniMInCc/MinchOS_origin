#!/usr/bin/env python3
"""Scratch-only chapter 9 mutations; retain actual outcomes, not textbook predictions."""
import argparse
import json
import os
from pathlib import Path
import shutil
import socket
import subprocess
import tempfile
import time
ROOT=Path(__file__).resolve().parents[1]
E=ROOT/'docs/ch09-evidence'; E.mkdir(exist_ok=True)
env=dict(os.environ)
env.update(RUSTUP_HOME='/home/dynamit/.local/share/minchos-tools/rustup',CARGO_HOME='/home/dynamit/.local/share/minchos-tools/cargo')
env['PATH']='/home/dynamit/.local/share/minchos-tools/bin:/home/dynamit/.local/share/minchos-tools/cargo/bin:'+env['PATH']
p=argparse.ArgumentParser(); p.add_argument('exercise',nargs='*',type=int,default=[1,2,3,4]); args=p.parse_args()
base=Path(tempfile.mkdtemp(prefix='ch09-exercises-',dir=env.get('TMPDIR','/home/dynamit/.hermes/cache/scratch')))
results=json.loads((E/'exercises.json').read_text()) if (E/'exercises.json').exists() else {}
def replace(root,path,old,new):
    f=root/path; s=f.read_text(); assert old in s,(path,old); f.write_text(s.replace(old,new))
def build(d,label):
    with (E/(label+'-build.log')).open('w') as f:
        subprocess.run(['make','build'],cwd=d,env=env,stdout=f,stderr=subprocess.STDOUT,check=True,timeout=120)
def qemu(d):
    return ['qemu-system-riscv64','-machine','virt','-m','128M','-nographic','-bios','default','-kernel',str(d/'os/target/riscv64gc-unknown-none-elf/release/os.bin')]
def boot(d,label):
    with (E/(label+'.log')).open('w') as f:
        try: rc=subprocess.run(qemu(d),stdout=f,stderr=subprocess.STDOUT,timeout=15).returncode
        except subprocess.TimeoutExpired: rc='timeout'
    return rc
for ex in args.exercise:
    d=base/f'ex{ex}'; shutil.copytree(ROOT,d,ignore=shutil.ignore_patterns('.git','target','ch09-evidence','__pycache__','.vscode'))
    if ex==1:
        replace(d,'os/src/task/tcb.rs','sync::{Arc, Weak}','sync::Arc')
        replace(d,'os/src/task/tcb.rs','Option<Weak<TaskControlBlock>>','Option<Arc<TaskControlBlock>>')
        replace(d,'os/src/task/tcb.rs','Arc::downgrade(self)','Arc::clone(self)')
        replace(d,'os/src/task/mod.rs','Arc::downgrade(&foster)','Arc::clone(&foster)')
    elif ex==2:
        replace(d,'os/src/task/tcb.rs','cx.kernel_sp = kernel_sp;','// exercise: retain copied parent kernel_sp')
    elif ex==3:
        replace(d,'os/src/task/mod.rs','if task.pid.0 != 0 && !inner.children.is_empty() {','if false && task.pid.0 != 0 && !inner.children.is_empty() {')
        # Keep the missing-orphan result visible but let idle audit finish.
        replace(d,'user/src/bin/initproc.rs','assert!(orphan);','println!("exercise3 orphan observed={}", orphan);')
        replace(d,'user/src/bin/initproc.rs','println!("orphan reaped PASS");','')
    elif ex==4:
        f=d/'user/src/bin/initproc.rs'
        f.write_text('''#![no_std]
#![no_main]
#[macro_use] extern crate user_lib;
#[no_mangle] pub fn main() -> i32 {
 let pid=user_lib::fork(); assert!(pid>=0);
 if pid==0 { for _ in 0..32 {user_lib::yield_now();} return 42; }
 println!("exercise4 init exits without wait"); 0
}
''')
    elif ex==0: pass  # unmutated GDB control
    else: raise ValueError('only mutation exercises 1-4; exercise5 is normal acceptance, COW optional not implemented')
    if ex in [0,2]:
        replace(d,'os/src/task/mod.rs','mod context;', '#[no_mangle] static mut CH09_RUNNING_PID: usize = 0;\nmod context;')
        replace(d,'os/src/task/mod.rs','p.current = Some(task);', 'unsafe { CH09_RUNNING_PID = task.pid.0; }\n            p.current = Some(task);')
    label=f'ex{ex}'; build(d,label)
    results[label]={'scratch':str(d),'run_returncode':boot(d,label)}
    if ex in [0,2]:
        # Break at exact entry (before Rust prologue), not source-line breakpoint.
        with socket.socket() as s: s.bind(('127.0.0.1',0)); port=s.getsockname()[1]
        with (E/(label+'-gdb-serial.log')).open('w') as serial:
            proc=subprocess.Popen(qemu(d)+['-S','-gdb',f'tcp:127.0.0.1:{port}'],stdout=serial,stderr=subprocess.STDOUT)
            try:
                time.sleep(.4)
                script=d/'probe.gdb'
                script.write_text('set pagination off\nset confirm off\nset language c\n'+f'target remote 127.0.0.1:{port}\n'+
                    'hbreak *trap_handler\nset $hits=0\ncommands\nsilent\nprintf "ENTRY pid=%lu sp=%#lx sepc=%#lx scause=%#lx\\n", *(unsigned long *)&CH09_RUNNING_PID, $sp, $sepc, $scause\nset $hits=$hits+1\nif $hits>=12\ndetach\nquit\nend\ncontinue\nend\ncontinue\nquit\n')
                with (E/(label+'-gdb.log')).open('w') as out:
                    try:
                        g=subprocess.run(['gdb','-nx','-batch',str(d/'os/target/riscv64gc-unknown-none-elf/release/os'),'-x',str(script)],stdout=out,stderr=subprocess.STDOUT,timeout=25)
                        results[label]['gdb_returncode']=g.returncode
                    except subprocess.TimeoutExpired: results[label]['gdb_returncode']='timeout'
            finally: proc.terminate(); proc.wait(timeout=5)
    text=(E/(label+'.log')).read_text()
    results[label]['tail']=text[-3000:]
    (E/'exercises.json').write_text(json.dumps(results,ensure_ascii=False,indent=2)+'\n')
    print(label,results[label]['run_returncode'],text[-900:])
print('scratch retained:',base)
