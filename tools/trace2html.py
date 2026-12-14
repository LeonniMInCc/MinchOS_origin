#!/usr/bin/env python3
"""Render one recorded boot as a portable offline HTML report."""
import argparse
import json
from pathlib import Path
from trace_model import parse

TEMPLATE = Path(__file__).with_name("trace_view.html")

def render(model, source):
    data = dict(model, source=source)
    payload = json.dumps(data, ensure_ascii=False, separators=(",", ":"))
    # Prevent untrusted program names from ending the JSON script element.
    payload = payload.replace("&", "\\u0026").replace("<", "\\u003c").replace(">", "\\u003e")
    return TEMPLATE.read_text().replace("__TRACE_DATA__", payload)

def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("log", type=Path)
    ap.add_argument("html", type=Path)
    ap.add_argument("--json", type=Path)
    args = ap.parse_args()
    model = parse(args.log.read_text(errors="replace"))
    args.html.parent.mkdir(parents=True, exist_ok=True)
    args.html.write_text(render(model, args.log.name))
    if args.json:
        args.json.parent.mkdir(parents=True, exist_ok=True)
        args.json.write_text(json.dumps(model, ensure_ascii=False, indent=2))
    print(f"{model['stats']['events']} events, {len(model['processes'])} process instances → {args.html}")
    for warning in model["warnings"]:
        print("WARNING:", warning)

if __name__ == "__main__":
    main()
