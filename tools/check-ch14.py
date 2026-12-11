#!/usr/bin/env python3
"""Complete local chapter 14 verification, or audit previously produced evidence."""
import ch12_env  # noqa: F401
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import sys

ROOT=Path(__file__).resolve().parents[1]
OUT=ROOT/"docs/ch14-evidence"

def audit():
    report=json.loads((OUT/"grade.json").read_text())
    assert report["pass"] and report["failed_checks"]==0 and report["earned"]==report["total"]==45
    provenance=json.loads((OUT/"grader-provenance.json").read_text())
    summary={"grade":report,"qemu":{},"host_tests":{},"artifacts":{}}
    for mode in ("release","debug"):
        summary["qemu"][mode]=json.loads((OUT/f"{mode}-summary.json").read_text())
        kernel=ROOT/f"os/target/riscv64gc-unknown-none-elf/{mode}/os.bin"
        sha=hashlib.sha256(kernel.read_bytes()).hexdigest()
        assert summary["qemu"][mode]["kernel_sha256"]==sha
        if mode=="release":
            assert provenance["kernel_sha256"]==sha
        summary["artifacts"][mode]={"bytes":kernel.stat().st_size,"sha256":sha}
        tests={}
        for kind in ("host","fuse","elf"):
            text=(OUT/f"{kind}-test-{mode}.log").read_text()
            counts=list(map(int,re.findall(r"test result: ok\. (\d+) passed",text)))
            assert counts and "FAILED" not in text,(kind,text)
            if kind != "fuse":
                assert sum(counts)>0,(kind,text)
            # The image builder has no unit tests; its real-disk path is covered by QEMU tests.
            tests[kind]=counts
        summary["host_tests"][mode]=tests
        assert sum(tests["host"])>=18
        for crate in ("os","user","easy-fs","easy-fs-fuse"):
            text=(OUT/f"clippy-{crate}-{mode}.log").read_text()
            assert "Finished" in text and "error:" not in text and "warning:" not in text
    exercises=json.loads((OUT/"exercises.json").read_text())
    assert exercises["primary_sources_unchanged"] and exercises["mutex_if"]["bargcheck_detected"]
    assert exercises["late_enqueue"]["lost_notification"] and exercises["late_enqueue"]["deadlock"]
    for name,sha in exercises["source_before"].items():
        assert hashlib.sha256((ROOT/name).read_bytes()).hexdigest()==sha,name
    summary["exercises"]=exercises
    gdb=json.loads((OUT/"gdb-shutdown.json").read_text())
    assert gdb["gdb_exit"]==0
    text=(OUT/"gdb-shutdown.log").read_text()
    assert re.search(r"^a1\s+0x1\s+1",text,re.M) and re.search(r"^sie\s+0x200",text,re.M)
    summary["gdb"]=gdb
    assert (OUT/"demo.html").is_file()
    text=(OUT/"demo.log").read_text()
    assert "[trysem] PASS" in text and "dropped=0" in text and "差值 0 B" in text
    assert "[KERNEL PANIC]" not in text and "[用户程序 panic]" not in text
    versions=[]
    for cmd in (["rustc","--version"],["cargo","--version"],["qemu-system-riscv64","--version"],
                ["git","rev-parse","HEAD"]):
        versions.append(" ".join(cmd)+"\n"+subprocess.check_output(cmd,cwd=ROOT,text=True))
    (OUT/"versions.log").write_text("\n".join(versions))
    subprocess.run(["git","diff","--check"],cwd=ROOT,check=True)
    (OUT/"verification-summary.json").write_text(json.dumps(summary,indent=2,ensure_ascii=False))
    print(json.dumps({"grade":[report["earned"],report["total"]],
                      "host_tests":summary["host_tests"],"qemu_combinations":4,
                      "exercise_mutations_detected":2,"GDB_SBI_failure_reason":1},
                     ensure_ascii=False,indent=2))

def main():
    ap=argparse.ArgumentParser()
    ap.add_argument("--audit",action="store_true",help="check saved evidence and exact built kernel hashes")
    args=ap.parse_args()
    OUT.mkdir(parents=True,exist_ok=True)
    assert subprocess.check_output(["git","branch","--show-current"],cwd=ROOT,text=True).strip()=="ch14"
    if not args.audit:
        for name,arguments in (
            ("test",["tools/test-ch14.py"]),
            ("verify-release",["tools/verify-ch14.py","--mode","release"]),
            ("verify-debug",["tools/verify-ch14.py","--mode","debug"]),
            ("exercise",["tools/exercise-ch14.py"]),
            ("debug",["tools/debug-ch14.py"]),
            ("grade",["tools/grade-ch14.py"]),
            ("demo",["tools/demo-ch14.py"]),
        ):
            print(name,flush=True)
            p=subprocess.run([sys.executable,*arguments],cwd=ROOT,capture_output=True,text=True)
            (OUT/f"run-{name}.log").write_text(p.stdout+p.stderr)
            print(p.stdout+p.stderr,end="",flush=True)
            p.check_returncode()
    audit()

if __name__=="__main__":main()
