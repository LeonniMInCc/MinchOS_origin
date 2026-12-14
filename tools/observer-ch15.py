#!/usr/bin/env python3
"""Assert a fixed syscall workload crosses its deadline only when traced."""
import json
import re
from ch15_run import OUT, build, capture
from trace_model import parse

def main():
    results={}
    for setting in ("off","basic","detail"):
        kernel,disk=build("observer-"+setting,trace="1" if setting!="off" else "0",
                          detail="1" if setting=="detail" else "0")
        rows=[]
        for repeat in range(3):
            label=f"observer-{setting}-{repeat}"
            log,meta=capture(label,kernel,disk,["observer","exit"],pause=0)
            match=re.search(r"\[observer\] calls=(\d+) elapsed_ms=(\d+) deadline_ms=(\d+) missed=(\d+)",log)
            assert match,"missing observer result"
            count,elapsed,deadline,missed=map(int,match.groups())
            assert count==1024 and missed==int(elapsed>deadline)
            meta.update(calls=count,elapsed_ms=elapsed,deadline_ms=deadline,missed=bool(missed))
            if setting!="off":
                model=parse(log)
                assert not model["warnings"] and model["complete"]
                meta["trace"]=model["stats"]
            else:
                assert "@EV" not in log and b"@EV" not in kernel.read_bytes()
            rows.append(meta)
        results[setting]=rows
        print(setting,[(r["elapsed_ms"],r["missed"]) for r in rows],flush=True)
    assert all(not r["missed"] for r in results["off"]),results
    assert all(r["missed"] for name in ("basic","detail") for r in results[name]),results
    (OUT/"observer.json").write_text(json.dumps(results,ensure_ascii=False,indent=2))
    print("Observer effect verified across three runs per configuration.")

if __name__=="__main__":main()
