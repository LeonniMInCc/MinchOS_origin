#!/usr/bin/env python3
"""Run the unmodified instructor chapter 15 grader from one pinned Git ref."""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile
from ch15_run import ROOT, OUT, build

PIN = "269a2b5ae6d11d8ba646ec341f9572e5cdc48375"


def main():
    kernel, disk = build("grader-off", trace="", detail="")
    scratch = Path(tempfile.mkdtemp(prefix="ch15-grade-", dir=os.environ["TMPDIR"]))
    hashes = {}
    for name in ("tools/grade.py", "tools/checker.py", "docs/checkpoints.toml", "docs/ch15.md"):
        content = subprocess.check_output(["git", "show", f"{PIN}:{name}"], cwd=ROOT)
        path = scratch / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(content)
        hashes[name] = hashlib.sha256(content).hexdigest()
        if name == "docs/ch15.md":
            (OUT / "instructor-ch15.md").write_bytes(content)
    for name in ("os", "user", "easy-fs"):
        (scratch / name).symlink_to(ROOT / name, target_is_directory=True)
    qemu = ["qemu-system-riscv64", "-machine", "virt", "-nographic", "-bios", "default",
            "-kernel", str(kernel), "-global", "virtio-mmio.force-legacy=false",
            "-drive", f"file={disk},if=none,format=raw,id=lab",
            "-device", "virtio-blk-device,drive=lab"]
    command = ["python3", str(scratch / "tools/grade.py"), "--ch", "15",
               "--json", "--out", str(OUT / "grade.json"), "--", *qemu]
    result = subprocess.run(command, cwd=scratch, capture_output=True, text=True)
    (OUT / "grader.log").write_text(result.stdout + result.stderr)
    (OUT / "grader-provenance.json").write_text(json.dumps({
        "ref": PIN, "sha256": hashes,
        "kernel_sha256": hashlib.sha256(kernel.read_bytes()).hexdigest(),
        "command": command, "returncode": result.returncode,
    }, ensure_ascii=False, indent=2))
    print(result.stdout + result.stderr)
    result.check_returncode()
    report = json.loads((OUT / "grade.json").read_text())
    assert report["pass"] and report["failed_checks"] == 0, report
    print(f'CH15 original grader: {report["earned"]}/{report["total"]}, pass={report["pass"]}')


if __name__ == "__main__":
    main()
