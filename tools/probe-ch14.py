#!/usr/bin/env python3
"""Build/run a real chapter 14 guest probe on a fresh scratch disk."""
import ch12_env  # noqa: F401
import argparse
import importlib.util
import os
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
spec = importlib.util.spec_from_file_location("ch13_verify", ROOT / "tools/verify-ch13.py")
assert spec is not None and spec.loader is not None
runner = importlib.util.module_from_spec(spec)
spec.loader.exec_module(runner)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--mode", default="release", choices=("release", "debug"))
    parser.add_argument("--name", default="waitcheck")
    parser.add_argument("--label", default="probe")
    parser.add_argument("--expect", default="[waitcheck] PASS")
    args = parser.parse_args()
    work = Path(tempfile.mkdtemp(prefix="ch14-probe-", dir=os.environ["TMPDIR"]))
    disk = work / "probe.img"
    subprocess.run(["make", "build", f"MODE={args.mode}", f"FS_IMG={disk}"], cwd=ROOT, check=True)
    kernel = ROOT / f"os/target/riscv64gc-unknown-none-elf/{args.mode}/os.bin"
    text, timed, command = runner.boot(kernel, disk, True, [args.name, "exit"])
    out = ROOT / "docs/ch14-evidence"
    out.mkdir(parents=True, exist_ok=True)
    (out / f"{args.label}-{args.mode}.log").write_text(text)
    print(text[text.find("[initproc]"):])
    assert not timed, "guest timed out"
    assert args.expect in text, f"missing behavioral completion: {args.expect}"
    assert "[KERNEL PANIC]" not in text and "[用户程序 panic]" not in text
    assert "无泄漏" in text and "差值 0 B" in text


if __name__ == "__main__":
    main()
