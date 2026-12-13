#!/usr/bin/env python3
"""Execute unchanged original grader/checker/checkpoints from ONE pinned ref."""
import argparse
import hashlib
import ch12_env  # noqa: F401
import json
import os
from pathlib import Path
import subprocess
import tempfile
ROOT=Path(__file__).resolve().parents[1]
PIN='269a2b5ae6d11d8ba646ec341f9572e5cdc48375'
def main():
    out=ROOT/'docs/ch12-evidence'; out.mkdir(parents=True,exist_ok=True)
    scratch=Path(tempfile.mkdtemp(prefix='ch12-grade-',dir=os.environ['TMPDIR']))
    hashes={}
    for path in ['tools/grade.py','tools/checker.py','docs/checkpoints.toml']:
        b=subprocess.check_output(['git','show',f'{PIN}:{path}'],cwd=ROOT)
        p=scratch/path; p.parent.mkdir(parents=True,exist_ok=True); p.write_bytes(b)
        hashes[path]=hashlib.sha256(b).hexdigest()
    (scratch/'easy-fs').symlink_to(ROOT/'easy-fs',target_is_directory=True)
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--campus-args', action='store_true', help='use the course Makefile transport arguments')
    parser.add_argument('--label', choices=('grade', 'grade-campus-warn'), default='grade')
    args = parser.parse_args()
    disk=scratch/'grade.img'
    subprocess.run(['cargo','run','--quiet','--manifest-path',str(ROOT/'easy-fs-fuse/Cargo.toml'),'--',str(disk)],check=True)
    kernel=ROOT/'os/target/riscv64gc-unknown-none-elf/release/os.bin'
    qemu=['qemu-system-riscv64','-machine','virt','-nographic','-bios','default','-kernel',str(kernel)]
    if not args.campus_args:
        qemu += ['-global','virtio-mmio.force-legacy=false']
    device = 'virtio-blk-device,drive=ch12'
    if args.campus_args:
        device += ',bus=virtio-mmio-bus.0'
    qemu += ['-drive',f'file={disk},if=none,format=raw,id=ch12','-device',device]
    command=['python3',str(scratch/'tools/grade.py'),'--ch','12','--json','--out',str(out/(args.label+'.json')),'--',*qemu]
    p=subprocess.run(command,cwd=scratch,capture_output=True,text=True)
    (out/('grader.log' if args.label == 'grade' else args.label+'.log')).write_text(p.stdout+p.stderr)
    (out/('grader-provenance.json' if args.label == 'grade' else args.label+'-provenance.json')).write_text(json.dumps(dict(ref=PIN,sha256=hashes,command=command,returncode=p.returncode),indent=2))
    print(p.stdout,p.stderr)
    raise SystemExit(p.returncode)
if __name__=='__main__':main()
