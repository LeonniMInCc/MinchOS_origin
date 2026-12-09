#!/usr/bin/env python3
"""Verify actual embedded ELF bytes, entry points, and permissions per profile."""
from pathlib import Path
import json
import struct
ROOT=Path(__file__).resolve().parents[1]
def verify(mode):
    kernel=(ROOT/f"os/target/riscv64gc-unknown-none-elf/{mode}/os").read_bytes()
    report=[]
    for src in sorted((ROOT/"user/src/bin").glob("*.rs")):
        p=ROOT/f"user/target/riscv64gc-unknown-none-elf/{mode}/{src.stem}.elf"
        data=p.read_bytes()
        assert data[:6]==b"\x7fELF\x02\x01"
        entry=struct.unpack_from('<Q',data,24)[0]
        assert entry==0x10000,(p,entry)
        assert data in kernel,f"stale embedded ELF: {p}"
        phoff=struct.unpack_from('<Q',data,32)[0]
        entsize,count=struct.unpack_from('<HH',data,54)
        flags=[struct.unpack_from('<II',data,phoff+i*entsize)[1] for i in range(count) if struct.unpack_from('<I',data,phoff+i*entsize)[0]==1]
        assert all(not (f&2 and f&1) for f in flags),p
        report.append(dict(app=src.stem,entry=hex(entry),size=len(data),load_flags=flags))
    assert len(report)>=18
    return report
if __name__=='__main__':
    import sys
    print(json.dumps({m:verify(m) for m in (sys.argv[1:] or ['release','debug'])},indent=2))
