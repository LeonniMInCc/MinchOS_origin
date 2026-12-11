#!/usr/bin/env python3
"""Record the chapter demonstration and produce offline HTML plus parsed JSON."""
import argparse
import json
from ch15_run import ROOT, OUT, build, capture
from trace_model import parse
from trace2html import render

def main():
    ap=argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--mode",choices=("release","debug"),default="release")
    ap.add_argument("--tick-ms",type=int,choices=(1,10),default=10)
    ap.add_argument("--detail",choices=("0","1"),default="1")
    args=ap.parse_args()
    kernel,disk=build("trace",args.mode,"1",args.detail,args.tick_ms)
    commands=[line.strip() for line in (ROOT/"tools/trace-input.txt").read_text().splitlines()
              if line.strip() and not line.lstrip().startswith("#")]
    assert commands and commands[-1]=="exit","input must end with exit"
    metadata_pauses=[.06 if i%2==0 else .006 for i in range(len(commands))]
    log,metadata=capture("trace",kernel,disk,commands,pause=metadata_pauses)
    metadata.update(commands=commands,input_pauses_seconds=metadata_pauses)
    model=parse(log)
    assert model["complete"] and model["status"]=="ok" and not model["warnings"]
    (ROOT/"docs/trace.log").write_text(log)
    (ROOT/"docs/trace.html").write_text(render(model,"trace.log"))
    (OUT/"trace.json").write_text(json.dumps(model,ensure_ascii=False,indent=2))
    (OUT/"trace-run.json").write_text(json.dumps(metadata,ensure_ascii=False,indent=2))
    print(json.dumps(model["stats"],ensure_ascii=False,indent=2))
    print(ROOT/"docs/trace.html")

if __name__=="__main__":main()
