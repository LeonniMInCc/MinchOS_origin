#!/usr/bin/env python3
"""Create only absent images; reject stale programs without touching existing disks."""
import os
from ch13_image import Image
from pathlib import Path
import subprocess,sys
image,user=map(Path,sys.argv[1:3]);blocks=sys.argv[3]if len(sys.argv)>3 else '4096'
if not image.exists():
    image.parent.mkdir(parents=True,exist_ok=True)
    subprocess.run([os.environ.get('CARGO', 'cargo'),'run','--offline','--quiet','--manifest-path','easy-fs-fuse/Cargo.toml','--',str(image),str(user),blocks],check=True)
files=Image(image).files()
stale=[p.stem for p in user.glob('*.elf')if files.get(p.stem)!=p.read_bytes()]
if stale:
    raise SystemExit(f'Existing {image} has stale/missing ELF files: {stale}. Disk NOT modified. Use a fresh FS_IMG=path; archive your old disk explicitly.')
print(f'image current; preserved {image}')
