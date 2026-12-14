#!/usr/bin/env python3
"""Format checks, host tests, strict Clippy and real bare-metal builds."""
import ch12_env  # noqa: F401
import os,subprocess,tempfile
from pathlib import Path
ROOT=Path(__file__).resolve().parents[1]
OUT=ROOT/'docs/ch13-evidence';OUT.mkdir(parents=True,exist_ok=True)
def run(name,cmd,cwd=ROOT,env=None):
    p=subprocess.run(cmd,cwd=cwd,env=env,capture_output=True,text=True)
    (OUT/(name+'.log')).write_text(p.stdout+p.stderr)
    if p.returncode:print(p.stdout,p.stderr);raise SystemExit(p.returncode)
    print(name,'PASS')
def main():
    scratch=Path(tempfile.mkdtemp(prefix='ch13-tests-',dir=os.environ['TMPDIR']))
    for crate in ['easy-fs','easy-fs-fuse','os','user']:
        run('fmt-'+crate,['cargo','fmt','--','--check'],ROOT/crate)
    for mode in ['release','debug']:
        flags=['--release']if mode=='release'else[]
        run('host-test-'+mode,['cargo','test','--manifest-path','easy-fs/Cargo.toml',*flags])
        run('fuse-test-'+mode,['cargo','test','--manifest-path','easy-fs-fuse/Cargo.toml',*flags])
        for crate in ['easy-fs','easy-fs-fuse','os','user']:
            target=['--all-targets']if crate.startswith('easy-fs')else['--bins']
            run('clippy-'+crate+'-'+mode,['cargo','clippy',*target,*flags,'--','-D','warnings'],ROOT/crate)
        run('build-'+mode,['make','build','MODE='+mode,'FS_IMG='+str(scratch/(mode+'.img'))])
        test=scratch/('elf-test-'+mode)
        run('elf-compile-'+mode,['rustc','--edition','2021','--test','os/src/mm/elf.rs','-o',str(test),*(['-O']if mode=='release'else[])])
        env=dict(os.environ,CH13_ELF=str(ROOT/f'user/target/riscv64gc-unknown-none-elf/{mode}/00hello_world.elf'))
        run('elf-test-'+mode,[str(test)],env=env)
if __name__=='__main__':main()
