#!/usr/bin/env python3
"""Run the original same-ref chapter13 grader, without editing its criteria."""
import ch12_env  # noqa: F401
import hashlib,json,os,subprocess,tempfile
from pathlib import Path
ROOT=Path(__file__).resolve().parents[1]
def main():
    out=ROOT/'docs/ch13-evidence';out.mkdir(parents=True,exist_ok=True)
    scratch=Path(tempfile.mkdtemp(prefix='ch13-grade-',dir=os.environ['TMPDIR']))
    pin=subprocess.check_output(['git','rev-parse','origin/main'],cwd=ROOT,text=True).strip();hashes={}
    for path in ['tools/grade.py','tools/checker.py','docs/checkpoints.toml']:
        b=subprocess.check_output(['git','show',f'{pin}:{path}'],cwd=ROOT)
        p=scratch/path;p.parent.mkdir(parents=True,exist_ok=True);p.write_bytes(b);hashes[path]=hashlib.sha256(b).hexdigest()
    for name in ['easy-fs','os','user']:(scratch/name).symlink_to(ROOT/name,target_is_directory=True)
    disk=scratch/'grade.img';user=ROOT/'user/target/riscv64gc-unknown-none-elf/release'
    subprocess.run(['cargo','run','--quiet','--manifest-path',str(ROOT/'easy-fs-fuse/Cargo.toml'),'--',str(disk),str(user)],check=True)
    qemu=['qemu-system-riscv64','-machine','virt','-nographic','-bios','default','-kernel',str(ROOT/'os/target/riscv64gc-unknown-none-elf/release/os.bin'),'-global','virtio-mmio.force-legacy=false','-drive',f'file={disk},if=none,format=raw,id=ch13','-device','virtio-blk-device,drive=ch13']
    cmd=['python3',str(scratch/'tools/grade.py'),'--ch','13','--json','--out',str(out/'grade.json'),'--',*qemu]
    p=subprocess.run(cmd,cwd=scratch,capture_output=True,text=True)
    (out/'grader.log').write_text(p.stdout+p.stderr)
    files=__import__('ch13_image').Image(disk).files()
    assert 'grade.txt'in files and files['grade.txt']==b'hello from ccnuos\npipes connect processes\neverything is a file\n'
    (out/'grader-provenance.json').write_text(json.dumps(dict(ref=pin,sha256=hashes,command=cmd,returncode=p.returncode,grade_file_hex=files['grade.txt'].hex()),indent=2))
    print(p.stdout,p.stderr);raise SystemExit(p.returncode)
if __name__=='__main__':main()
