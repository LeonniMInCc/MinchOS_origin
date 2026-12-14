#!/usr/bin/env python3
"""Run the unchanged campus grader with a fresh source copy and disposable disk."""
import ch12_env  # noqa: F401
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import tomllib

ROOT = Path(__file__).resolve().parents[1]
PIN = "269a2b5ae6d11d8ba646ec341f9572e5cdc48375"
ORIGINAL = ("tools/grade.py", "tools/checker.py", "docs/checkpoints.toml")


def validate_grade(report, expected_chapters):
    assert report["pass"] and report["failed_checks"] == 0, "grader failed"
    chapters = report["chapters"]
    assert sorted(c["chapter"] for c in chapters) == sorted(expected_chapters), "missing/duplicate chapters"
    for chapter in chapters:
        assert chapter["checks"], "empty checks"
        assert all(not c["fails"] for c in chapter["checks"]), "grader check failed"
        assert chapter["points"] == sum(c["points"] for c in chapter["checks"]), "chapter total"
        assert chapter["earned"] == sum(c["earned"] for c in chapter["checks"]), "chapter earned total"
        assert chapter["earned"] == chapter["points"], "chapter incomplete score"
    assert report["total"] == sum(c["points"] for c in chapters), "report total"
    assert report["earned"] == report["total"], "report earned total"


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def snapshot(source, work):
    """Copy sources, never personal images or build caches."""
    ignore = shutil.ignore_patterns("target", "__pycache__", "*.pyc", ".git", "fs.img")
    for name in ("os", "user", "easy-fs", "easy-fs-fuse", "tools"):
        shutil.copytree(source / name, work / name, ignore=ignore)
    for name in ("Makefile", "rust-toolchain.toml"):
        shutil.copy2(source / name, work / name)
    originals = {}
    for name in ORIGINAL:
        data = subprocess.check_output(["git", "show", f"{PIN}:{name}"], cwd=ROOT)
        target = work / name
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(data)
        originals[name] = hashlib.sha256(data).hexdigest()
    sources = {str(p.relative_to(work)): sha(p) for p in sorted(work.rglob("*")) if p.is_file()}
    return originals, sources


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--ch", type=int, choices=range(1, 17))
    ap.add_argument("--mode", choices=("release", "debug"), default="release")
    ap.add_argument("--legacy", action="store_true")
    ap.add_argument("--source", type=Path, default=ROOT)
    ap.add_argument("--out", type=Path, default=ROOT / "docs/ch16-evidence")
    a = ap.parse_args()
    a.source = a.source.resolve()
    a.out = a.out.resolve()
    a.out.mkdir(parents=True, exist_ok=True)
    scope = f"ch{a.ch}" if a.ch else "all"
    label = f"grade-{scope}-{a.mode}-v{1 if a.legacy else 2}"
    report_path = a.out / (label + ".json")
    # Never accept an earlier report if this invocation fails before writing one.
    if report_path.exists():
        report_path.unlink()
    with tempfile.TemporaryDirectory(prefix="ch16-grade-", dir=os.environ["TMPDIR"]) as temporary:
        work = Path(temporary)
        originals, sources = snapshot(a.source, work)
        disk = work / "disk.img"
        env = dict(os.environ)
        for variable in ("TRACE", "TRACE_DETAIL", "TICK_MS", "LOG", "FS_IMG", "MODE"):
            env.pop(variable, None)
        build_cmd = ["make", "build", f"MODE={a.mode}", "TRACE=", "TRACE_DETAIL=", "LOG=INFO", f"FS_IMG={disk}"]
        build = subprocess.run(build_cmd, cwd=work, env=env, capture_output=True, text=True, timeout=180)
        (a.out / (label + "-build.log")).write_text(build.stdout + build.stderr)
        build.check_returncode()
        assert "warning:" not in build.stderr, build.stderr
        kernel = work / f"os/target/riscv64gc-unknown-none-elf/{a.mode}/os.bin"
        qemu = ["qemu-system-riscv64", "-machine", "virt", "-nographic", "-bios", "default",
                "-kernel", str(kernel), "-global", f"virtio-mmio.force-legacy={'true' if a.legacy else 'false'}",
                "-drive", f"file={disk},if=none,format=raw,id=lab", "-device", "virtio-blk-device,drive=lab"]
        command = [sys.executable, str(work / "tools/grade.py"),
                   *(["--ch", str(a.ch)] if a.ch else []), "--json", "--out", str(report_path), "--", *qemu]
        before = sha(disk)
        proc = subprocess.run(command, cwd=work, env=env, capture_output=True, text=True, timeout=600)
        (a.out / (label + ".log")).write_text(proc.stdout + proc.stderr)
        provenance = {"ref": PIN, "source_root": str(a.source), "source_sha256": sources,
                      "original_sha256": originals, "kernel_sha256": sha(kernel),
                      "kernel_bytes": kernel.stat().st_size, "image_before_sha256": before,
                      "image_after_sha256": sha(disk), "command": command, "returncode": proc.returncode,
                      "mode": a.mode, "modern": not a.legacy, "build_command": build_cmd}
        (a.out / (label + "-provenance.json")).write_text(json.dumps(provenance, ensure_ascii=False, indent=2) + "\n")
        print(proc.stdout + proc.stderr, end="", flush=True)
        report = json.loads(report_path.read_text()) if report_path.exists() else None
        if proc.returncode and report:
            print(json.dumps(report, ensure_ascii=False, indent=2))
        proc.check_returncode()
        assert report is not None, "missing grade output"
        checks = tomllib.loads((work / "docs/checkpoints.toml").read_text())["chapter"]
        expected = [a.ch] if a.ch else [c["n"] for c in checks]
        validate_grade(report, expected)
        assert {name: sha(work / name) for name in ORIGINAL} == originals
        print(f"{label}: {report['earned']}/{report['total']}, failed_checks={report['failed_checks']}")


if __name__ == "__main__":
    main()
