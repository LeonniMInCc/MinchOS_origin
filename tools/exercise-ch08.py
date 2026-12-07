#!/usr/bin/env python3
"""Six chapter exercises in isolated source copies; never mutate normal sources."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import socket
import subprocess
import tempfile
import time
ROOT = Path(__file__).resolve().parents[1]
E = ROOT/'docs/ch08-evidence'
SCRATCH = Path(os.environ.get('TMPDIR','/home/dynamit/.hermes/cache/scratch'))
def replace(root, path, old, new):
    p = root/path
    s = p.read_text()
    assert old in s, (path, old)
    p.write_text(s.replace(old,new))
def clone(label):
    d = Path(tempfile.mkdtemp(prefix='ch08-'+label+'-',dir=SCRATCH))
    for name in ['os','user','tools']:
        shutil.copytree(ROOT/name,d/name,ignore=shutil.ignore_patterns('target','__pycache__','link_app.S'))
    shutil.copy2(ROOT/'Makefile',d/'Makefile')
    # Mutation exercises must reach the architectural fault instead of stopping
    # in the normal invariant test that is specifically designed to catch them.
    replace(d,'os/src/task/mod.rs','memory.protection_test(id);','// mutation: bypass normal invariant check')
    return d
def build(d,label):
    p = subprocess.run(['make','build'],cwd=d,capture_output=True,timeout=180)
    (E/(label+'-build.log')).write_bytes(p.stdout+p.stderr)
    p.check_returncode()
def qemu(d):
    return ['qemu-system-riscv64','-machine','virt','-m','128M','-nographic','-bios','default','-kernel',str(d/'os/target/riscv64gc-unknown-none-elf/release/os.bin')]
def run(d,label):
    try:
        p = subprocess.run(qemu(d),capture_output=True,timeout=20)
        out = p.stdout+p.stderr
    except subprocess.TimeoutExpired as e:
        out = (e.stdout or b'')+(e.stderr or b'')+b'\nOBSERVED TIMEOUT\n'
    (E/(label+'.log')).write_bytes(out)
    return out.decode(errors='replace')
def gdb(d,label,extra='',cause=12):
    with socket.socket() as sock:
        sock.bind(('127.0.0.1',0)); port = sock.getsockname()[1]
    commands = f'''set pagination off
set confirm off
set architecture riscv:rv64
file {d}/os/target/riscv64gc-unknown-none-elf/release/os
target remote localhost:{port}
hbreak *trap_return
continue
delete breakpoints
python
import gdb
for i in range(10000):
    # Raw remote step bypasses GDB's instruction read at an unmapped PC.
    gdb.execute('maintenance packet s', to_string=True)
    gdb.execute('maintenance flush register-cache', to_string=True)
    if int(gdb.parse_and_eval('$scause')) == {cause}:
        assert int(gdb.parse_and_eval('$sstatus')) & (1 << 18) == 0
        print('FIRST ARCHITECTURAL FAULT cause={cause} step=' + str(i))
        print(gdb.execute('info registers pc sp satp scause stval sepc sstatus priv', to_string=True))
        break
else:
    raise RuntimeError('no instruction fault')
end
{extra}
detach
quit
'''
    script = d/'fault.gdb'; script.write_text(commands)
    with (E/(label+'-serial.log')).open('wb') as serial:
        proc = subprocess.Popen(qemu(d)+['-S','-gdb',f'tcp:127.0.0.1:{port}'],stdout=serial,stderr=subprocess.STDOUT)
        try:
            time.sleep(.3)
            p = subprocess.run(['gdb','-nx','-batch','-x',str(script)],capture_output=True,timeout=90)
            out = p.stdout+p.stderr
            (E/(label+'-gdb.log')).write_bytes(out)
            p.check_returncode()
            assert b'FIRST ARCHITECTURAL FAULT' in out
        finally:
            proc.terminate(); proc.wait(timeout=5)
    return out.decode(errors='replace')
def user_program(d, body):
    (d/'user/src/bin/00hello_world.rs').write_text('''#![no_std]
#![no_main]
#[macro_use] extern crate user_lib;
#[no_mangle] pub fn main() -> i32 {
'''+body+'\n0\n}\n')
def main():
    ap=argparse.ArgumentParser(); ap.add_argument('exercise', nargs='*',type=int); args=ap.parse_args()
    results={}
    for n in args.exercise or range(1,7):
        label=f'ex{n}'
        if n==6:
            text=(E/'release.log').read_text()
            rows=re.findall(r'TASK (\d+) satp=(0x[0-9a-f]+) page_table_frames=(\d+)',text)
            assert len(rows)==11
            results[label]={'tasks':rows,'total_user_page_table_frames':sum(int(x[2]) for x in rows)}
            (E/'ex6.json').write_text(json.dumps(results[label],indent=2)+'\n'); continue
        d=clone(label); results[label]={'scratch':str(d)}
        if n==1:
            replace(d,'os/src/mm/memory_set.rs','    set.map_trampoline();','    // mutation: omitted kernel trampoline')
            build(d,label); text=gdb(d,label)
            assert 'scause' in text and '0xc' in text
        elif n==2:
            # Both tables have U trampoline: S-mode cannot even fetch __restore.
            replace(d,'os/src/mm/memory_set.rs','PteFlags::R | PteFlags::X,','PteFlags::R | PteFlags::X | PteFlags::U,')
            user_program(d,'unsafe { core::arch::asm!("jr {0}", in(reg) 0xfffffffffffff000usize); }')
            build(d,label)
            extra='''# Debugger-controlled U execution independently tests the first trampoline CSR.
set $pc = 0xfffffffffffff000
set $priv = 0
maintenance packet s
maintenance flush register-cache
info registers pc scause sepc mcause mepc priv
python
assert int(gdb.parse_and_eval('$mcause')) == 2
assert int(gdb.parse_and_eval('$mepc')) & ((1 << 64) - 1) == 0xfffffffffffff000
end
printf "U TRAMPOLINE FIRST INSTRUCTION RESULT\\n"
info registers pc scause stval sepc sstatus priv
'''
            text=gdb(d,label,extra)
            assert 'U TRAMPOLINE FIRST INSTRUCTION RESULT' in text
        elif n==3:
            replace(d,'os/src/mm/memory_set.rs','set.insert_framed_area(TRAP_CONTEXT, TRAMPOLINE, PteFlags::R | PteFlags::W, id)', 'set.insert_framed_area(TRAP_CONTEXT, TRAMPOLINE, PteFlags::R | PteFlags::W | PteFlags::U, id)')
            user_program(d,'''unsafe {
    let p = (0xffffffffffffe000usize + 256) as *mut usize;
    p.write_volatile(p.read_volatile() | 256);
    core::arch::asm!("ecall", in("a7") 124usize, in("a0") 0usize, in("a1") 0usize, in("a2") 0usize);
}
println!("SPP mutation returned to user");''')
            build(d,label); text=gdb(d,label,cause=13)
            assert re.search(r'stval\s+0xffffffffffffe100', text)
            results[label]['observation']='Initial S restore load faults with SUM=0 before user SPP payload runs.'
        elif n==4:
            guarded = clone('ex4-guard')
            replace(guarded,'os/src/task/mod.rs','    info!("GUARDS and supervisor mappings PASS");','''    let (bottom, _) = kernel_stack_position(0);
    info!("GUARD PROBE address={:#x}", bottom - 8);
    unsafe { ((bottom - 8) as *mut usize).write_volatile(0xdeadbeef); }
    panic!("guard write unexpectedly succeeded");''')
            build(guarded,'ex4-guard'); guard_text=run(guarded,'ex4-guard')
            assert 'scause=0xf' in guard_text and '0xffffffffffffbff8' in guard_text
            results[label]['guard_scratch']=str(guarded)
            replace(d,'os/src/config.rs','id * (KERNEL_STACK_SIZE + PAGE_SIZE)','id * KERNEL_STACK_SIZE')
            replace(d,'os/src/mm/memory_set.rs','assert!(set.physical(bottom - PAGE_SIZE).is_none());','// mutation: adjacent stack replaces guard')
            # Use the bottom word of task 1 as live allocated data, not its unused top.
            # A downward overrun from task 0 reaches it without touching a task's
            # suspended call frames. Both stacks are still allocated at this point.
            replace(d,'os/src/task/mod.rs','    info!("GUARDS and supervisor mappings PASS");','''    let (bottom0, _) = kernel_stack_position(0);
    let (bottom1, _) = kernel_stack_position(1);
    unsafe {
        let live = bottom1 as *mut usize;
        live.write_volatile(0x12345678);
        let distance = bottom0 - bottom1;
        let overflow = (bottom0 - distance) as *mut usize;
        overflow.write_volatile(0xdeadbeef);
        info!("REMOVED GUARD live adjacent task1={:#x} before=0x12345678 after={:#x} overflow_from_task0={:#x}", bottom1, live.read_volatile(), bottom0);
        assert_eq!(live.read_volatile(), 0xdeadbeef);
    }
    info!("GUARDS and supervisor mappings PASS");''')
            build(d,label); text=run(d,label)
            assert 'after=0xdeadbeef' in text
        elif n==5:
            replace(d,'os/src/mm/memory_set.rs','pte.flags().contains(flags | PteFlags::U)','pte.flags().contains(flags)')
            user_program(d,'''let kernel = user_lib::sys_write_raw(1, 0x80200000, 8);
let context = user_lib::sys_write_raw(1, 0xffffffffffffe000usize + 272, 8);
println!("REMOVED U FILTER kernel={} context={}",kernel,context);
assert_eq!(kernel,-1); assert_eq!(context,8);''')
            build(d,label); text=run(d,label)
            assert 'REMOVED U FILTER kernel=-1 context=8' in text
        print(label, results[label])
    (E/('exercises-'+('-'.join(map(str,args.exercise)) or 'all')+'.json')).write_text(json.dumps(results,indent=2)+'\n')
if __name__=='__main__': main()
