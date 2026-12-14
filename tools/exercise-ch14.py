#!/usr/bin/env python3
"""Chapter 14 mutation exercises only in scratch source copies and scratch disks."""
from ch14_guest import Guest, ROOT, assert_clean
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile

OUT = ROOT / "docs/ch14-evidence"
SOURCES = [ROOT / "os/src/sync/objects.rs", ROOT / "os/src/sync/wait.rs", ROOT / "os/src/timer.rs"]

def digest(paths):
    return {str(p.relative_to(ROOT)): hashlib.sha256(p.read_bytes()).hexdigest() for p in paths}

def prepare(work, name, mutate=None):
    dest = work / name
    dest.mkdir()
    for directory in ("os", "user", "easy-fs", "easy-fs-fuse", "tools"):
        shutil.copytree(ROOT / directory, dest / directory,
                        ignore=shutil.ignore_patterns("target", "__pycache__"))
    shutil.copy2(ROOT / "Makefile", dest / "Makefile")
    if mutate:
        mutate(dest)
    disk = dest / "exercise.img"
    build = subprocess.run(["make", "build", "MODE=release", f"FS_IMG={disk}"],
                           cwd=dest, capture_output=True, text=True)
    (OUT / f"exercise-{name}-build.log").write_text(build.stdout + build.stderr)
    build.check_returncode()
    return dest, disk

def boot(dest, disk, name, command, normal):
    guest = Guest(dest / "os/target/riscv64gc-unknown-none-elf/release/os.bin", disk)
    try:
        guest.until("ccnuos> ")
        guest.send(command + "\nexit\n")
        guest.finish(timeout=12)
        if normal:
            assert_clean(guest)
        assert not guest.timed_out, guest.text[-2000:]
        return guest.text, guest.p.returncode
    finally:
        guest.close()
        (OUT / f"exercise-{name}.log").write_text(guest.text)

def single_check(dest):
    p = dest / "os/src/sync/objects.rs"
    source = p.read_text()
    start = source.index("    pub fn lock(&self) {")
    end = source.index("    pub fn unlock(&self)", start)
    source = source[:start] + """    pub fn lock(&self) {
        let busy = *self.locked.exclusive_access();
        if busy { self.waiters.wait(); }
        // Exercise mutation: wakeup is incorrectly treated as ownership.
        *self.locked.exclusive_access() = true;
    }
""" + source[end:]
    p.write_text(source)

def late_enqueue(dest):
    p = dest / "os/src/sync/wait.rs"
    source = p.read_text()
    start = source.index("    pub fn wait(&self) {")
    end = source.index("    pub fn notify_one(&self)", start)
    source = source[:start] + """    pub fn wait(&self) {
        let task = current_task().expect("no current task");
        block_current_and_run_next();
        self.tasks.exclusive_access().push_back(task);
    }

""" + source[end:]
    source = source.replace("        } else {\n            false", """        } else {
            warn!("EXERCISE lost wakeup: notification found an empty wait queue");
            false""")
    p.write_text(source)

def tick_hz(hz):
    def change(dest):
        p = dest / "os/src/timer.rs"
        source = p.read_text()
        assert "const TICKS_PER_SEC: usize = 100;" in source
        p.write_text(source.replace("const TICKS_PER_SEC: usize = 100;",
                                   f"const TICKS_PER_SEC: usize = {hz};"))
    return change

def main():
    OUT.mkdir(parents=True, exist_ok=True)
    before = digest(SOURCES)
    work = Path(tempfile.mkdtemp(prefix="ch14-exercises-", dir=os.environ["TMPDIR"]))
    result = {"scratch": str(work), "source_before": before}
    control, disk = prepare(work, "control")
    text, code = boot(control, disk, "control-barging", "bargcheck", True)
    assert "[bargcheck] PASS" in text
    result["control"] = {"exit": code, "bargcheck": True}

    broken, disk = prepare(work, "mutex-if", single_check)
    observations = []
    for attempt in range(3):
        text, code = boot(broken, disk, f"mutex-if-philosophers-{attempt}",
                          "19philosophers", False)
        observations.append({"host_exit": code,
                             "completed": "5 位哲学家都吃完了" in text,
                             "panic": "[用户程序 panic]" in text})
    text, code = boot(broken, disk, "mutex-if-barging", "bargcheck", False)
    assert "[bargcheck] PASS" not in text and "[用户程序 panic]" in text, text[-2000:]
    assert "occupied mutex" in text or "exclusivity broken" in text
    result["mutex_if"] = {"philosophers": observations, "bargcheck_detected": True,
                          "host_exit": code}

    broken, disk = prepare(work, "lost-wakeup", late_enqueue)
    text, code = boot(broken, disk, "lost-wakeup", "waitcheck", False)
    assert "EXERCISE lost wakeup" in text and "死锁：就绪队列已空" in text
    assert "[waitcheck] PASS" not in text and "全部进程执行完毕" not in text
    result["late_enqueue"] = {"lost_notification": True, "deadlock": True, "host_exit": code}
    result["slices"] = []
    for hz in (100, 1000):
        if hz == 100:
            dest, disk = control, control / "exercise.img"
        else:
            dest, disk = prepare(work, f"hz-{hz}", tick_hz(hz))
        for attempt in range(3):
            text, code = boot(dest, disk, f"hz-{hz}-{attempt}", "19philosophers", True)
            match = re.search(r"\[philosophers\] yield=(\d+) preempt=(\d+) block=(\d+) wake=(\d+)", text)
            assert match, text[-2000:]
            voluntary, preempt, block, wake = map(int, match.groups())
            assert voluntary == 30 and block == wake and preempt > 0
            result["slices"].append({"hz": hz, "slice_ms": 1000 // hz,
                                      "yield": voluntary, "preempt": preempt,
                                      "block": block, "wake": wake,
                                      "preempt_fraction": preempt / (voluntary + preempt)})
    assert digest(SOURCES) == before, "primary source changed during mutation exercises"
    result["primary_sources_unchanged"] = True
    (OUT / "exercises.json").write_text(json.dumps(result, indent=2, ensure_ascii=False))
    print(json.dumps(result, ensure_ascii=False, indent=2))

if __name__ == "__main__":
    main()
