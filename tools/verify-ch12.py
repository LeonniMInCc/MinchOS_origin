#!/usr/bin/env python3
"""Bounded serial runner; the only disks this script creates live in TMPDIR."""
import argparse
import ch12_env  # noqa: F401 - configure subprocess environment
import os
from pathlib import Path
import select
import subprocess
import time

ROOT = Path(__file__).resolve().parents[1]
def boot(kernel, disk, modern, commands=("exit",), timeout=25):
    cmd = ["qemu-system-riscv64", "-machine", "virt", "-nographic", "-bios", "default", "-kernel", str(kernel), "-global", f"virtio-mmio.force-legacy={'false' if modern else 'true'}", "-drive", f"file={disk},if=none,format=raw,id=ch12", "-device", "virtio-blk-device,drive=ch12"]
    p = subprocess.Popen(cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    assert p.stdin is not None and p.stdout is not None
    output = b""
    sent = False
    end = time.monotonic()+timeout
    while p.poll() is None and time.monotonic()<end:
        ready, _, _ = select.select([p.stdout], [], [], .05)
        if ready:
            chunk=os.read(p.stdout.fileno(),65536)
            output+=chunk
        if not sent and b"ccnuos>" in output:
            for command in commands:
                for b in (command+"\n").encode():
                    p.stdin.write(bytes([b])); p.stdin.flush(); time.sleep(.003)
                time.sleep(.2)
            sent=True
    timed=p.poll() is None
    if timed: p.kill()
    output+=p.communicate()[0]
    return output.decode(errors="replace"), timed, cmd

def main():
    ap=argparse.ArgumentParser()
    ap.add_argument("--mode", default="release")
    ap.add_argument("--out", type=Path)
    a=ap.parse_args()
    import tempfile
    out=a.out or Path(tempfile.mkdtemp(prefix="ch12-",dir=os.environ["TMPDIR"]))
    out.mkdir(parents=True,exist_ok=True)
    kernel=ROOT/f"os/target/riscv64gc-unknown-none-elf/{a.mode}/os.bin"
    for modern in (False,True):
        disk=out/f"v{2 if modern else 1}.img"
        subprocess.run(["cargo","run","--quiet","--manifest-path",str(ROOT/"easy-fs-fuse/Cargo.toml"),"--",str(disk)],check=True)
        for count in (1,2,3):
            text,timed,cmd=boot(kernel,disk,modern)
            (out/f"v{2 if modern else 1}-boot{count}.log").write_text(text)
            assert not timed,text[-2000:]
            assert "virtio-blk: 槽位" in text,text[-4000:]
            assert f"第 {count} 次启动" in text,text[-4000:]
            assert "进程上下文 DMA 自检通过" in text,text[-4000:]
            assert "无泄漏" in text and "[KERNEL PANIC]" not in text,text[-4000:]
            with disk.open('rb') as f:
                f.seek(35*512); assert int.from_bytes(f.read(8),'little')==count
            print(a.mode, "v2" if modern else "v1", count, "PASS")
    import hashlib
    import struct
    for kind, header in {
        'bad-magic': bytes(24),
        'overflow': struct.pack('<6I', 0x43434e55,4096,0xffffffff,32,1,4061),
        'out-of-capacity': struct.pack('<6I',0x43434e55,8192,1,32,2,8156),
    }.items():
        disk=out/f'{kind}.img'
        disk.write_bytes(header+bytes(4096*512-len(header)))
        before=hashlib.sha256(disk.read_bytes()).hexdigest()
        for modern in (False,True):
            text,timed,_=boot(kernel,disk,modern)
            (out/f'{kind}-v{2 if modern else 1}.log').write_text(text)
            assert not timed and '拒绝挂载无效超级块' in text and '[KERNEL PANIC]' not in text,text[-4000:]
            assert hashlib.sha256(disk.read_bytes()).hexdigest()==before
            print(a.mode,kind,'v2' if modern else 'v1','UNCHANGED PASS')
    # create_new prevents accidental overwriting of any user's existing image.
    before_refusal=hashlib.sha256(disk.read_bytes()).hexdigest()
    refused=subprocess.run(['cargo','run','--quiet','--manifest-path',str(ROOT/'easy-fs-fuse/Cargo.toml'),'--',str(disk)],capture_output=True,text=True)
    assert refused.returncode != 0
    assert hashlib.sha256(disk.read_bytes()).hexdigest()==before_refusal
    print("evidence:",out)
if __name__=="__main__": main()
