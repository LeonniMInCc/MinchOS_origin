#!/usr/bin/env python3
"""Exercise an idle blocked reader and a 200-byte unpaced UART burst."""
from ch14_guest import Guest, ROOT, assert_clean
import argparse
import os
from pathlib import Path
import subprocess
import tempfile
import time

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--label', default='uart')
    ap.add_argument('--mode', default='release')
    args = ap.parse_args()
    work = Path(tempfile.mkdtemp(prefix='ch14-uart-', dir=os.environ['TMPDIR']))
    disk = work/'uart.img'
    subprocess.run(['make', 'build', f'MODE={args.mode}', f'FS_IMG={disk}'], cwd=ROOT, check=True)
    g = Guest(ROOT/f'os/target/riscv64gc-unknown-none-elf/{args.mode}/os.bin', disk)
    out = ROOT/'docs/ch14-evidence'
    out.mkdir(parents=True, exist_ok=True)
    try:
        g.until('ccnuos> ')
        g.send('uartcheck\n')
        g.until('[uartcheck] READY for 200 bytes')
        deadline = time.monotonic() + .25
        while time.monotonic() < deadline:
            g.pump()
        g.send(bytes(65+i%26 for i in range(200)))
        g.until('ccnuos> ')
        g.send('exit\n')
        g.finish()
        assert_clean(g)
        assert '[uartcheck] PASS' in g.text, g.text[-3000:]
        print('[uartcheck] PASS')
    finally:
        g.close()
        (out/f'{args.label}-{args.mode}.log').write_text(g.text)
if __name__ == '__main__':
    main()
