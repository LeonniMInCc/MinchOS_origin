#!/usr/bin/env python3
"""Reproduce ch12 build, host, actual guest and unchanged-grader evidence."""
import ch12_env  # noqa: F401
import json
import os
from pathlib import Path
import runpy
import shutil
import subprocess
import tempfile
import time
ROOT=Path(__file__).resolve().parents[1]
OUT=ROOT/'docs/ch12-evidence'
OUT.mkdir(parents=True,exist_ok=True)

def run(name,args,cwd=ROOT):
    p=subprocess.run(args,cwd=cwd,capture_output=True,text=True)
    (OUT/f'{name}.log').write_text(p.stdout+p.stderr)
    print(name, p.returncode,flush=True)
    assert p.returncode==0,p.stdout+p.stderr
    return p.stdout

def main():
    run('versions',['sh','-c','rustc --version; cargo --version; qemu-system-riscv64 --version'])
    # The kernel build script embeds the matching profile's built user ELFs.
    for mode in ('debug', 'release'):
        run(f'user-{mode}', ['make', f'MODE={mode}', 'user'])
    for crate in ('easy-fs','easy-fs-fuse','os','user'):
        run(f'fmt-{crate}',['cargo','fmt','--check'],ROOT/crate)
        for mode in ('debug','release'):
            flags=['--release'] if mode=='release' else []
            run(f'clippy-{crate}-{mode}',['cargo','clippy','--all-targets',*flags,'--','-D','warnings'] if crate not in ('os','user') else ['cargo','clippy',*flags,'--','-D','warnings'],ROOT/crate)
    run('host-test',['make','test'])
    run('host-test-release',['cargo','test','--release','--manifest-path','easy-fs/Cargo.toml'])
    boot=runpy.run_path(str(ROOT/'tools/verify-ch12.py'))['boot']
    for mode in ('debug','release'):
        run(f'build-{mode}',['make',f'MODE={mode}','build'])
        scratch=Path(tempfile.mkdtemp(prefix=f'ch12-{mode}-',dir=os.environ['TMPDIR']))
        run(f'verify-{mode}',['python3','tools/verify-ch12.py','--mode',mode,'--out',str(scratch)])
        for log in scratch.glob('*.log'):
            shutil.copyfile(log,OUT/f'{mode}-{log.name}')
        kernel=ROOT/f'os/target/riscv64gc-unknown-none-elf/{mode}/os.bin'
        text,timed,command=boot(kernel,scratch/'v2.img',True,('15pipetest','12words | 13upper | 14wc','11forktest','exit'))
        (OUT/f'{mode}-ch11-regression.log').write_text(text)
        assert not timed,text[-3000:]
        for marker in ('[管道·子] 读到 EOF','行，','字节','[fork] 父进程回收了 pid','无泄漏'):
            assert marker in text,(mode,marker,text[-3000:])
        assert '[KERNEL PANIC]' not in text
    smoke=Path(tempfile.mkdtemp(prefix='ch12-make-run-',dir=os.environ['TMPDIR']))/'make-run.img'
    for count in (1,2):
        p=subprocess.Popen(['make','run',f'FS_IMG={smoke}'],cwd=ROOT,stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.STDOUT)
        time.sleep(2.5)
        try:
            text=p.communicate(b'exit\n',timeout=25)[0].decode(errors='replace')
        except subprocess.TimeoutExpired:
            p.kill(); text=p.communicate()[0].decode(errors='replace')
            (OUT/f'make-run-{count}.log').write_text(text)
            raise AssertionError('make run timed out')
        (OUT/f'make-run-{count}.log').write_text(text)
        assert p.returncode==0 and f'第 {count} 次启动' in text and '无泄漏' in text and '[KERNEL PANIC]' not in text,text[-3000:]
        assert int.from_bytes(smoke.read_bytes()[35*512:35*512+8],'little')==count
    run('embedded-elfs',['python3','tools/test-ch12.py'])
    run('original-grade',['python3','tools/grade-ch12.py'])
    run('build-warn', ['make', 'build', 'LOG=WARN'])
    run('campus-grade-warn', ['python3', 'tools/grade-ch12.py', '--campus-args', '--label', 'grade-campus-warn'])
    print('All assertions passed; evidence:',OUT)
if __name__=='__main__':main()
