#!/usr/bin/env python3
"""Verify real trace captures, four runtime combinations, and timer experiments."""
from collections import Counter
import json
import os
from ch15_run import OUT, build, capture
from trace_model import parse


def save(name, value):
    (OUT / name).write_text(json.dumps(value, ensure_ascii=False, indent=2))


def validate(log, *, deadlock=False):
    model = parse(log)
    assert model["complete"], "trace did not finish"
    assert model["status"] == ("deadlock" if deadlock else "ok")
    assert all(c.get("offcpu_us", 0) >= 0 for c in model["calls"])
    if deadlock:
        assert model["warnings"], "deadlock must leave blocked calls visible"
        assert any(c["end"] is None for c in model["calls"])
    else:
        assert not model["warnings"], model["warnings"]
        assert all(p["exit"] is not None for p in model["processes"])
        assert model["memory"]["baseline"]["used"] == model["memory"]["final"]["used"]
        assert model["frames"][-1]["used"] == model["memory"]["final"]["used"]
        assert all(c["end"] is not None for c in model["calls"])
    return model


def summarize(model):
    return dict(stats=model["stats"], process_instances=len(model["processes"]),
                pid_reuses=sum(p["generation"] > 1 for p in model["processes"]),
                blocks=dict(Counter(b["reason"] for p in model["processes"] for b in p["blocks"])),
                memory=model["memory"], frame_peak=max(f["used"] for f in model["frames"]),
                syscall_phases=dict(Counter(c["phase"] for c in model["calls"])),
                warnings=model["warnings"])


def philosopher_switches(model):
    processes = [p for p in model["processes"] if p["name"] == "19philosophers"]
    assert len(processes) == 6, len(processes)
    counts = Counter(r["reason"] for p in processes for r in p["runs"])
    preempt, voluntary = counts["preempt"], counts["yield"]
    assert preempt > 0 and voluntary > 0, counts
    return dict(reasons=dict(counts), preempt=preempt, voluntary_yield=voluntary,
                preempt_share_of_preempt_and_yield=preempt/(preempt+voluntary),
                scheduled_us=sum(r["end"]-r["start"] for p in processes for r in p["runs"]))


def main():
    matrix = {}
    release_pair = None
    commands = ["11forktest", "19philosophers", "20semaphore", "21condvar", "exit"]
    for mode in ("release", "debug"):
        kernel, disk = build(f"matrix-{mode}", mode=mode)
        if mode == "release":
            release_pair = kernel, disk
        for modern in (True, False):
            label = f"matrix-{mode}-v{2 if modern else 1}"
            log, metadata = capture(label, kernel, disk, commands, modern=modern, pause=.006)
            model = validate(log)
            assert model["detail"] and model["tick_us"] == 10_000
            reasons = {b["reason"] for p in model["processes"] for b in p["blocks"]}
            assert {"io", "child", "lock", "sem", "condvar"} <= reasons, reasons
            assert any(p["generation"] > 1 for p in model["processes"])
            assert any(p["code"] == 42 for p in model["processes"])
            assert all(s["complete"] for p in model["processes"] for s in p["layouts"])
            metadata.update(summarize(model))
            matrix[label] = metadata
            save("runtime-matrix.json", matrix)
            print(label, "PASS", model["stats"]["events"], "events", flush=True)
            label += "-deadlock"
            log, metadata = capture(label, kernel, disk, ["22deadlock"],
                                    modern=modern, pause=.006, deadlock=True)
            model = validate(log, deadlock=True)
            metadata.update(summarize(model))
            matrix[label] = metadata
            save("runtime-matrix.json", matrix)
            print(label, "PASS (guest status=deadlock)", flush=True)

    assert release_pair is not None
    switches = {}
    for tick in (10, 1):
        kernel, disk = release_pair if tick == 10 else build("slice-1ms", tick_ms=1)
        rows = []
        for repeat in range(3):
            label = f"slice-{tick}ms-{repeat}"
            log, metadata = capture(label, kernel, disk, ["19philosophers", "exit"], pause=.006)
            model = validate(log)
            assert model["tick_us"] == tick*1000
            metadata.update(philosopher_switches(model), tick_us=model["tick_us"])
            rows.append(metadata)
            switches[str(tick)] = rows
            save("switches.json", switches)
        print(f"{tick}ms philosopher switches:", [(r["preempt"], r["voluntary_yield"]) for r in rows], flush=True)
    # Compare all three runs, not a single noisy sample.
    assert sum(r["preempt"] for r in switches["1"]) > sum(r["preempt"] for r in switches["10"]), switches

    off = {}
    for setting in ("", "0"):
        label = "off-default" if not setting else "off-zero"
        # A parent environment must not silently enable an explicit/default-off build.
        old = {key: os.environ.get(key) for key in ("TRACE", "TRACE_DETAIL")}
        try:
            os.environ.update(TRACE="1", TRACE_DETAIL="1")
            kernel, disk = build(label, trace=setting, detail="")
        finally:
            for key, value in old.items():
                if value is None:
                    os.environ.pop(key, None)
                else:
                    os.environ[key] = value
        assert b"@EV" not in kernel.read_bytes(), "disabled kernel contains trace marker"
        for modern in (True, False):
            run_label = f"{label}-v{2 if modern else 1}"
            log, metadata = capture(run_label, kernel, disk, ["00hello_world", "exit"], modern=modern)
            assert "@EV" not in log and "你好，我是跑在 U 态的第一个用户程序" in log
            off[run_label] = metadata
            save("trace-off.json", off)
            print(run_label, "PASS, no marker in binary or output", flush=True)
    print("CH15 runtime verification PASS", flush=True)


if __name__ == "__main__":
    main()
