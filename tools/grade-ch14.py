#!/usr/bin/env python3
"""Run the unmodified same-ref chapter 14 grader with explicit disk transport."""
import ch12_env  # noqa: F401
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
PIN = "269a2b5ae6d11d8ba646ec341f9572e5cdc48375"

def main():
    out = ROOT / "docs/ch14-evidence"
    out.mkdir(parents=True, exist_ok=True)
    scratch = Path(tempfile.mkdtemp(prefix="ch14-grade-", dir=os.environ["TMPDIR"]))
    hashes = {}
    for name in ("tools/grade.py", "tools/checker.py", "docs/checkpoints.toml", "docs/ch14.md"):
        content = subprocess.check_output(["git", "show", f"{PIN}:{name}"], cwd=ROOT)
        path = scratch / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(content)
        hashes[name] = hashlib.sha256(content).hexdigest()
        if name == "docs/ch14.md":
            (out / "instructor-ch14.md").write_bytes(content)
    for name in ("os", "user", "easy-fs"):
        (scratch / name).symlink_to(ROOT / name, target_is_directory=True)
    disk = scratch / "grader.img"
    subprocess.run(["cargo", "run", "--quiet", "--manifest-path",
                    str(ROOT / "easy-fs-fuse/Cargo.toml"), "--", str(disk),
                    str(ROOT / "user/target/riscv64gc-unknown-none-elf/release")], check=True)
    kernel = ROOT / "os/target/riscv64gc-unknown-none-elf/release/os.bin"
    qemu = ["qemu-system-riscv64", "-machine", "virt", "-nographic", "-bios", "default",
            "-kernel", str(kernel), "-global", "virtio-mmio.force-legacy=false",
            "-drive", f"file={disk},if=none,format=raw,id=lab",
            "-device", "virtio-blk-device,drive=lab"]
    command = ["python3", str(scratch / "tools/grade.py"), "--ch", "14",
               "--json", "--out", str(out / "grade.json"), "--", *qemu]
    result = subprocess.run(command, cwd=scratch, capture_output=True, text=True)
    (out / "grader.log").write_text(result.stdout + result.stderr)
    (out / "grader-provenance.json").write_text(json.dumps({
        "ref": PIN, "sha256": hashes, "kernel_sha256": hashlib.sha256(kernel.read_bytes()).hexdigest(),
        "command": command, "returncode": result.returncode,
    }, ensure_ascii=False, indent=2))
    print(result.stdout + result.stderr)
    result.check_returncode()
    report = json.loads((out / "grade.json").read_text())
    assert report["pass"] and report["failed_checks"] == 0, report
    print(f'CH14 original grader: {report["earned"]}/{report["total"]}, pass={report["pass"]}')

if __name__ == "__main__":
    main()
