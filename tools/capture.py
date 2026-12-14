#!/usr/bin/env python3
"""Capture serial output and send one burst after the guest prompt."""
import os
from pathlib import Path
import select
import subprocess
import sys
import time

def main():
    if len(sys.argv) < 3:
        raise SystemExit("usage: capture.sh LOG QEMU [ARGS...]")
    log = Path(sys.argv[1])
    timeout = float(os.environ.get("CCNUOS_TIMEOUT", "30"))
    input_path = os.environ.get("CCNUOS_INPUT")
    payload = Path(input_path).read_bytes() if input_path else b""
    if payload and not payload.endswith(b"\n"):
        payload += b"\n"
    p = subprocess.Popen(sys.argv[2:], stdin=subprocess.PIPE,
                         stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    assert p.stdout is not None and p.stdin is not None
    data = bytearray()
    sent = False
    timed = False
    deadline = time.monotonic() + timeout
    try:
        while p.poll() is None and time.monotonic() < deadline:
            if select.select([p.stdout], [], [], .05)[0]:
                data.extend(os.read(p.stdout.fileno(), 65536))
            if not sent and b"ccnuos> " in data:
                if payload:
                    p.stdin.write(payload)
                    p.stdin.flush()
                sent = True
        timed = p.poll() is None
        if timed:
            p.kill()
        rest, _ = p.communicate()
        data.extend(rest)
    finally:
        if p.poll() is None:
            p.kill()
            p.wait()
        log.parent.mkdir(parents=True, exist_ok=True)
        log.write_bytes(data)
    print(f"[capture] {log}: {len(data)} bytes, exit={p.returncode}, timeout={timed}")
    if timed:
        return 124
    return p.returncode

if __name__ == "__main__":
    raise SystemExit(main())
