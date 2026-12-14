"""Build and capture actual ch15 QEMU runs on disposable images."""
import ch12_env  # noqa: F401
from ch14_guest import Guest, ROOT, assert_clean
from pathlib import Path
import hashlib
import os
import shutil
import subprocess
import tempfile
import time

OUT = ROOT / "docs/ch15-evidence"

def build(label, mode="release", trace="1", detail="1", tick_ms=10):
    OUT.mkdir(parents=True, exist_ok=True)
    work = Path(tempfile.mkdtemp(prefix="ch15-", dir=os.environ["TMPDIR"]))
    disk = work / "disk.img"
    command = ["make", "build", f"MODE={mode}", f"TRACE={trace}",
               f"TRACE_DETAIL={detail}", f"TICK_MS={tick_ms}", f"FS_IMG={disk}"]
    result = subprocess.run(command, cwd=ROOT, capture_output=True, text=True)
    (OUT / f"{label}-build.log").write_text(result.stdout + result.stderr)
    result.check_returncode()
    assert "warning:" not in result.stderr, result.stderr
    kernel = work / "os.bin"
    shutil.copyfile(ROOT / f"os/target/riscv64gc-unknown-none-elf/{mode}/os.bin", kernel)
    return kernel, disk

def capture(label, kernel, disk, commands, *, modern=True,
            pause: float | list[float] | tuple[float, ...] = .04, deadlock=False):
    guest = Guest(kernel, disk, modern=modern)
    begin = time.monotonic()
    try:
        guest.until("ccnuos> ")
        for index, command in enumerate(commands):
            # A real host delay simulates interactive input; pump continuously.
            delay = pause[index] if isinstance(pause, (list, tuple)) else pause
            deadline = time.monotonic() + delay
            while time.monotonic() < deadline:
                guest.pump(min(.01, max(0, deadline-time.monotonic())))
            guest.send(command + "\n")
            if command == "exit" or (deadlock and command == "22deadlock"):
                break
            guest.until("ccnuos> ", timeout=60)
        guest.finish(timeout=60)
        if deadlock:
            # OpenSBI syscon-poweroff may map SRST failure to host status 0.
            # Verify explicit guest status and forbidden success text instead.
            assert not guest.timed_out and guest.p.returncode in (0, 1)
            assert "死锁：就绪队列已空" in guest.text
            assert "status=deadlock" in guest.text
            for bad in ("[KERNEL PANIC]", "[用户程序 panic]", "居然吃上了"):
                assert bad not in guest.text
            assert "就绪队列已空，全部进程执行完毕" not in guest.text
        else:
            assert_clean(guest)
        return guest.text, dict(returncode=guest.p.returncode, host_seconds=time.monotonic()-begin,
                               kernel_sha256=hashlib.sha256(kernel.read_bytes()).hexdigest(),
                               kernel_bytes=kernel.stat().st_size, command=guest.command)
    finally:
        guest.close()
        (OUT / f"{label}.log").write_text(guest.text)
