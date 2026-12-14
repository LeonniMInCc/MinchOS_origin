"""Versioned serial event parser. Addresses remain strings for exact browser display."""
from bisect import bisect_right
from collections import Counter
import re
from typing import Any

EVENT_RE = re.compile(r"@EV (\w+) t=(\d+)((?: [a-z_]+=[^\s]+)*)\r?\n")
SYSCALLS = {24:"dup",35:"unlink",56:"open",57:"close",59:"pipe",62:"lseek",
            63:"read",64:"write",93:"exit",124:"yield",169:"get_time",172:"getpid",
            220:"fork",221:"exec",260:"waitpid",1010:"mutex_create",1011:"mutex_lock",
            1012:"mutex_unlock",1020:"sem_create",1021:"sem_down",1022:"sem_up",
            1023:"sem_try_down",1024:"listdir",1030:"condvar_create",1031:"condvar_wait",
            1032:"condvar_signal",1033:"condvar_broadcast",1040:"stats",
            1050:"rwlock_create",1051:"rwlock_read",1052:"rwlock_write",
            1053:"rwlock_read_unlock",1054:"rwlock_write_unlock",1055:"rwlock_try_write"}

def virtual_address(vpn):
    if not 0 <= vpn < (1 << 27):
        raise ValueError("VPN outside SV39")
    address = vpn << 12
    if address & (1 << 38):
        address |= ((1 << 64) - 1) ^ ((1 << 39) - 1)
    return f"0x{address:016x}"

def fold_gaps(idle, threshold_us):
    # Match the viewer: zero selects the uncompressed, real-time axis.
    return [[a,b] for a,b in idle if threshold_us > 0 and b-a > threshold_us]

def parse(log: str) -> dict[str, Any]:
    events = []
    previous_t = -1
    for match in EVENT_RE.finditer(log):
        kind, stamp, tail = match.groups()
        fields = dict(pair.split("=", 1) for pair in tail.split())
        t, seq = int(stamp), int(fields.pop("seq", "0"))
        if seq != len(events)+1 or t < previous_t:
            raise ValueError(f"event sequence/time discontinuity at {seq}")
        events.append(dict(kind=kind,t=t,seq=seq,fields=fields,
                           bytes=len(match.group().rstrip("\r\n").encode())+1))
        previous_t = t
    if not events or events[0]["kind"] != "begin":
        raise ValueError("no complete trace start; use TRACE=1")
    if sum(e["kind"] == "begin" for e in events) != 1:
        raise ValueError("multiple boots in one stream")
    if events[0]["fields"].get("version","1") != "1":
        raise ValueError("unsupported trace version")

    processes, alive, generations, by_uid = [], {}, Counter(), {}
    calls, pending, layouts, frames, idle, warnings = [], {}, {}, [], [], []
    running, idle_start = None, None
    detail = events[0]["fields"].get("detail") == "1"
    memory = {}
    def proc(fields):
        pid = int(fields["pid"])
        if pid not in alive:
            raise ValueError(f"event for unknown/dead pid {pid}")
        return alive[pid]
    def close_run(t, reason):
        nonlocal running
        if running is not None:
            p, start = running
            p["runs"].append(dict(start=start,end=t,reason=reason))
            running = None
    for e in events:
        k, t, f = e["kind"], e["t"], e["fields"]
        if k == "new":
            pid, ppid = int(f["pid"]), int(f["ppid"])
            if pid in alive:
                raise ValueError(f"PID {pid} reused while alive")
            parent = alive.get(ppid)
            if ppid >= 0 and parent is None:
                raise ValueError(f"missing live parent {ppid}")
            generations[pid] += 1
            p = dict(uid=f'{pid}:{e["seq"]}',pid=pid,generation=generations[pid],
                     parent=parent["uid"] if parent else None,
                     name=parent["name"] if parent else "initproc",
                     born=t,exit=None,code=None,runs=[],blocks=[],layouts=[],execs=[])
            processes.append(p)
            alive[pid] = by_uid[p["uid"]] = p
        elif k == "sched":
            p = proc(f)
            close_run(t,"next")
            if idle_start is not None:
                idle.append([idle_start,t])
                idle_start = None
            running = (p,t)
        elif k in ("desched","block","exit"):
            p = proc(f)
            if running and running[0] is p:
                close_run(t, f.get("reason",k))
            if k == "block":
                p["blocks"].append(dict(start=t,end=None,reason=f.get("reason","unknown")))
            elif k == "exit":
                p["exit"], p["code"] = t, int(f["code"])
                for call in pending.values():
                    if call["uid"] == p["uid"]:
                        call.update(end=t,phase="terminated")
                pending = {n:c for n,c in pending.items() if c["uid"] != p["uid"]}
                del alive[p["pid"]]
        elif k == "wake":
            p = proc(f)
            if not p["blocks"] or p["blocks"][-1]["end"] is not None:
                raise ValueError("wake without block")
            p["blocks"][-1]["end"] = t
        elif k == "idle":
            if running:
                raise ValueError("idle while task running")
            if idle_start is None:
                idle_start = t
        elif k == "exec":
            p = proc(f)
            p["name"] = bytes.fromhex(f["name"]).decode("utf-8",errors="replace")
            p["execs"].append(dict(t=t,name=p["name"]))
        elif k == "layout":
            p = proc(f)
            if f["phase"] == "begin":
                snap = dict(id=e["seq"],t=t,reason=f["reason"],areas=[],complete=False)
                p["layouts"].append(snap)
                layouts[e["seq"]] = (p,snap)
            elif f["phase"] == "end":
                owner, snap = layouts.pop(int(f["snapshot"]))
                if owner is not p:
                    raise ValueError("layout owner changed")
                snap["complete"] = True
        elif k == "area":
            p = proc(f)
            owner, snap = layouts[int(f["snapshot"])]
            if owner is not p:
                raise ValueError("area owner changed")
            vpn, pages = int(f["vpn"],16), int(f["pages"])
            if pages <= 0:
                raise ValueError("empty area")
            snap["areas"].append(dict(va=virtual_address(vpn),vpn=f["vpn"],pages=pages,
                                      ppn=f.get("ppn"),perm=f["perm"],role=f["role"]))
        elif k == "sys":
            p = proc(f)
            ident = int(f["id"])
            phase = f.get("phase","enter")
            if phase == "enter":
                c = dict(uid=p["uid"],pid=p["pid"],id=ident,name=SYSCALLS.get(ident,str(ident)),
                         span=e["seq"],start=t,end=None,phase="enter",ret=None)
                calls.append(c)
                if detail:
                    pending[e["seq"]] = c
            elif phase in ("return","replace"):
                span = int(f["span"])
                c = pending.pop(span)
                if c["uid"] != p["uid"] or c["id"] != ident:
                    raise ValueError("syscall pair mismatch")
                c.update(end=t,phase=phase,ret=int(f["ret"]))
            else:
                raise ValueError("unknown syscall phase")
        elif k == "frame":
            frames.append(dict(t=t,op=f["op"],ppn=f["ppn"],used=int(f["used"]),total=int(f["total"])))
        elif k == "memory":
            memory[f["phase"]] = dict(t=t,used=int(f["used"]))
        elif k == "end":
            if e is not events[-1]:
                raise ValueError("events after end")
            if "through_seq" in f and int(f["through_seq"]) != e["seq"]-1:
                raise ValueError("end count mismatch")
            if "bytes" in f and int(f["bytes"]) != sum(v["bytes"] for v in events[:-1]):
                raise ValueError("trace byte count mismatch")
            close_run(t,"end")
            if idle_start is not None:
                idle.append([idle_start,t])
                idle_start = None
        elif k != "begin":
            raise ValueError(f"unknown event {k}")

    complete = events[-1]["kind"] == "end"
    if not complete:
        warnings.append("日志未包含 end，尾部开放区间不计入已验证时长。")
    if layouts:
        warnings.append(f"{len(layouts)} 个地址空间快照未结束。")
    if pending:
        warnings.append(f"{len(pending)} 次系统调用尚无返回或退出事件。")

    # Prefix sums make syscall CPU-overlap accounting O(calls * log(runs)).
    integrals = {}
    for p in processes:
        starts, ends, totals = [], [], [0]
        for run in p["runs"]:
            starts.append(run["start"]); ends.append(run["end"])
            totals.append(totals[-1]+run["end"]-run["start"])
        if running is not None and running[0] is p:
            # A returned call can precede the final deschedule in a truncated log.
            # Use only the observed prefix for overlap; keep public runs unclosed.
            start, end = running[1], events[-1]["t"]
            starts.append(start); ends.append(end)
            totals.append(totals[-1] + end - start)
        integrals[p["uid"]] = (starts,ends,totals)
    def scheduled_until(uid,t):
        starts, ends, totals = integrals[uid]
        i = bisect_right(ends,t)
        return totals[i] + (max(0,t-starts[i]) if i < len(starts) else 0)
    for c in calls:
        if c["end"] is not None:
            wall = c["end"]-c["start"]
            busy = scheduled_until(c["uid"],c["end"])-scheduled_until(c["uid"],c["start"])
            c.update(wall_us=wall,scheduled_us=busy,offcpu_us=wall-busy)

    if frames:
        owned = set()
        for frame in frames:
            ppn = frame["ppn"]
            if frame["op"] == "alloc":
                if ppn in owned: raise ValueError("double allocation")
                owned.add(ppn)
            elif frame["op"] == "free":
                if ppn not in owned: raise ValueError("free of unknown frame")
                owned.remove(ppn)
            else: raise ValueError("unknown frame operation")
            if frame["used"] != len(owned):
                raise ValueError("frame accounting mismatch")
        if "final" in memory and frames[-1]["used"] != memory["final"]["used"]:
            raise ValueError("final frame count mismatch")

    kinds = Counter(e["kind"] for e in events)
    reasons = Counter(r["reason"] for p in processes for r in p["runs"])
    area_costs = [(b["t"]-a["t"])/a["bytes"] for a,b in zip(events,events[1:])
                  if a["kind"] == b["kind"] == "area"]
    end_fields = events[-1]["fields"] if complete else {}
    stats = dict(events=len(events),event_bytes=sum(e["bytes"] for e in events),
                 duration_us=events[-1]["t"]-events[0]["t"],
                 scheduled_us=sum(r["end"]-r["start"] for p in processes for r in p["runs"]),
                 idle_us=sum(b-a for a,b in idle),kinds=dict(kinds),reasons=dict(reasons),
                 area_cost_samples=len(area_costs),
                 area_us_per_byte=sum(area_costs)/len(area_costs) if area_costs else None,
                 emit_us=int(end_fields["emit_us"]) if "emit_us" in end_fields else None)
    return dict(version=1,start=events[0]["t"],end=events[-1]["t"],
                complete=complete,status=end_fields.get("status","incomplete"),
                detail=detail,tick_us=int(events[0]["fields"].get("tick_us","0")),
                processes=processes,calls=calls,frames=frames,idle=idle,memory=memory,
                warnings=warnings,stats=stats)
