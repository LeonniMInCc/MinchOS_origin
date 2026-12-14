#!/usr/bin/env python3
"""Real-kernel trace contract, initially red on the chapter 14 implementation."""
import ch12_env  # noqa: F401
from ch14_guest import Guest, ROOT, assert_clean
import os
from pathlib import Path
import re
import subprocess
import tempfile

def main():
    work=Path(tempfile.mkdtemp(prefix="ch15-probe-",dir=os.environ["TMPDIR"]))
    disk=work/"probe.img"
    result=subprocess.run(["make","build","TRACE=1","TRACE_DETAIL=1",f"FS_IMG={disk}"],cwd=ROOT,capture_output=True,text=True)
    out=ROOT/"docs/ch15-evidence";out.mkdir(parents=True,exist_ok=True)
    (out/"probe-build.log").write_text(result.stdout+result.stderr)
    result.check_returncode()
    guest=Guest(ROOT/"os/target/riscv64gc-unknown-none-elf/release/os.bin",disk)
    try:
        guest.until("ccnuos> ")
        guest.send("waitcheck\n19philosophers\n21condvar\nexit\n")
        guest.finish()
        assert_clean(guest)
        events=re.findall(r"@EV (\w+) t=(\d+)",guest.text)
        assert events,"TRACE=1 must emit real structured kernel events"
        kinds={k for k,_ in events}
        assert {"new","sched","block","wake","exit","sys","area","frame"} <= kinds,kinds
        print("trace events:",len(events),"kinds:",sorted(kinds))
    finally:
        guest.close()
        (out/"probe.log").write_text(guest.text)
if __name__=="__main__":main()
