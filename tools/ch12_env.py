"""Local lab toolchain; preserve caller overrides and never use the system temp directory."""
import os
from pathlib import Path
BASE=Path('/home/dynamit/.local/share/minchos-tools')
os.environ.setdefault('RUSTUP_HOME',str(BASE/'rustup'))
os.environ.setdefault('CARGO_HOME',str(BASE/'cargo'))
os.environ['PATH']=f"{BASE/'bin'}:{os.environ['CARGO_HOME']}/bin:"+os.environ.get('PATH','')
os.environ.setdefault('TMPDIR','/home/dynamit/.hermes/cache/scratch')
Path(os.environ['TMPDIR']).mkdir(parents=True,exist_ok=True)
