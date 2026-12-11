#!/usr/bin/env python3
"""Capture actual deadlock shutdown ABI and an idle WFI register state."""
from ch14_guest import Guest, ROOT
import json
import re
import os
from pathlib import Path
import socket
import select
import time
import subprocess
import tempfile

def port():
    with socket.socket() as s:
        s.bind(('127.0.0.1', 0))
        return s.getsockname()[1]

def main():
    work=Path(tempfile.mkdtemp(prefix='ch14-gdb-',dir=os.environ['TMPDIR']))
    out=ROOT/'docs/ch14-evidence'
    out.mkdir(parents=True,exist_ok=True)
    elf=ROOT/'os/target/riscv64gc-unknown-none-elf/release/os'
    dis=subprocess.check_output(['gdb','-nx','-q','-batch','-ex',f'file {elf}','-ex',"disassemble /r 'os::sbi::shutdown'"],text=True)
    found=re.search(r'(0x[0-9a-f]+).*?ecall',dis)
    assert found is not None,dis
    ecall=found.group(1)
    disk=work/'gdb.img'
    subprocess.run(['cargo','run','--quiet','--manifest-path',str(ROOT/'easy-fs-fuse/Cargo.toml'),'--',str(disk),str(ROOT/'user/target/riscv64gc-unknown-none-elf/release')],check=True)
    endpoint=port()
    g=Guest(str(elf)+'.bin',disk,extra=['-gdb',f'tcp:127.0.0.1:{endpoint}'])
    try:
        g.until('ccnuos> ')
        commands=work/'shutdown.gdb'
        commands.write_text(f"""set pagination off
set confirm off
set language c
file {elf}
target remote 127.0.0.1:{endpoint}
echo IDLE_REGISTERS\\n
info registers pc sstatus sie sip
x/5i $pc-8
python assert int(gdb.parse_and_eval('$sstatus')) & 2 == 0
python assert int(gdb.parse_and_eval('$sie')) & 0x220 == 0x200
break *{ecall}
commands
silent
echo SRST_ECALL_REGISTERS\\n
info registers pc a0 a1 a6 a7
python assert int(gdb.parse_and_eval('$a0')) == 0
python assert int(gdb.parse_and_eval('$a1')) == 1
python assert int(gdb.parse_and_eval('$a6')) == 0
python assert int(gdb.parse_and_eval('$a7')) == 0x53525354
detach
quit
end
python print('GDB_ARMED', flush=True)
continue
""")
        p=subprocess.Popen(['gdb','-nx','-q','-batch','-x',str(commands)],stdout=subprocess.PIPE,stderr=subprocess.STDOUT)
        # Wait for the breakpoint to be installed before triggering the guest.
        assert p.stdout is not None
        prefix=b''
        deadline=time.monotonic()+15
        while b'GDB_ARMED' not in prefix and time.monotonic()<deadline:
            if select.select([p.stdout],[],[],.1)[0]:
                prefix+=os.read(p.stdout.fileno(),65536)
        assert b'GDB_ARMED' in prefix,prefix
        g.send('22deadlock\n')
        log=(prefix+p.communicate(timeout=30)[0]).decode(errors='replace')
        g.finish()
        (out/'gdb-shutdown.log').write_text(log)
        (out/'gdb-deadlock-serial.log').write_text(g.text)
        assert p.returncode == 0 and not g.timed_out, log
        assert 'SRST_ECALL_REGISTERS' in log and '死锁：就绪队列已空' in g.text,log
        # Exact registers are retained for review; don't infer host exit from SBI reason.
        print(log)
        print('QEMU exit:',g.p.returncode)
        (out/'gdb-shutdown.json').write_text(json.dumps({'gdb_exit':p.returncode,'qemu_exit':g.p.returncode,'command':g.command},indent=2))
    finally:
        g.close()
if __name__=='__main__':main()