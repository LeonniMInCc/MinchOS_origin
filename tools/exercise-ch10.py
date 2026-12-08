#!/usr/bin/env python3
"""Scratch-only exercise 1 mutation and exercise 5 UART measurements."""
from pathlib import Path
import importlib.util, json, os, shutil, subprocess, tempfile, time
ROOT=Path(__file__).resolve().parents[1]
E=ROOT/'docs/ch10-evidence'
spec=importlib.util.spec_from_file_location('verify',ROOT/'tools/verify-ch10.py')
v=importlib.util.module_from_spec(spec); spec.loader.exec_module(v)
spec=importlib.util.spec_from_file_location('acceptance',ROOT/'tools/test-ch10.py')
t=importlib.util.module_from_spec(spec); spec.loader.exec_module(t)

def copy(name):
    dest=Path(tempfile.mkdtemp(prefix='ch10-'+name+'-',dir=os.environ.get('TMPDIR','/home/dynamit/.hermes/cache/scratch')))
    for directory in ['os','user']:
        shutil.copytree(ROOT/directory,dest/directory,ignore=shutil.ignore_patterns('target','link_app.S'))
    (dest/'tools').mkdir(); shutil.copy2(ROOT/'tools/build-user.py',dest/'tools/build-user.py')
    shutil.copy2(ROOT/'Makefile',dest/'Makefile'); shutil.copy2(ROOT/'rust-toolchain.toml',dest/'rust-toolchain.toml')
    return dest

def build(dest,name):
    with (E/(name+'-build.log')).open('w') as f:
        subprocess.run(['make','build'],cwd=dest,env=v.env,stdout=f,stderr=subprocess.STDOUT,check=True,timeout=180)

def main():
    results={}
    dest=copy('borrow'); path=dest/'os/src/syscall/fs.rs'
    text=path.read_text(); assert 'file.read(buf)' in text
    path.write_text(text.replace('file.read(buf)','crate::task::borrowed_read(fd, buf)'))
    path=dest/'os/src/task/mod.rs'
    path.write_text(path.read_text()+'''
pub fn borrowed_read(fd: usize, buf: crate::fs::UserBuffer) -> Option<usize> {
    let task = current();
    let inner = task.inner.exclusive_access();
    inner.fd_table.get(fd)?.as_ref()?.read(buf)
}
''')
    build(dest,'exercise-borrow'); t.ROOT=dest; g=t.Guest()
    try:
        g.until('already borrowed',timeout=30)
        results['borrow']={'observed':'RefCell already borrowed panic on empty stdin','scratch':str(dest)}
    finally:
        g.close(); (E/'exercise-borrow.log').write_bytes(g.data)
    for variant in ['single','multi']:
        dest=copy(variant)
        (dest/'user/src/bin/input_count.rs').write_text('''#![no_std]
#![no_main]
#[macro_use] extern crate user_lib;
#[no_mangle]
pub fn main() -> i32 {
    println!("INPUT COUNT READY");
    let mut bytes=[0u8;64]; let mut count=0; let mut calls=0;
    loop {
        let n=user_lib::read(0,&mut bytes); assert!(n>0); calls+=1;
        for &b in &bytes[..n as usize] {
            if b==b'\\n' { println!("INPUT COUNT bytes={} calls={}",count,calls); return 0; }
            assert_eq!(b,b'x'); count+=1;
        }
    }
}
''')
        if variant=='multi':
            path=dest/'os/src/fs.rs'; text=path.read_text()
            assert 'buf.store(&[byte])' in text
            path.write_text(text.replace('buf.store(&[byte])','''let mut bytes = alloc::vec![byte];
        while bytes.len() < buf.bytes.len() {
            match crate::sbi::console_getchar() {
                Some(c) => bytes.push(c),
                None => break,
            }
        }
        buf.store(&bytes)'''))
        build(dest,'exercise-'+variant); t.ROOT=dest
        measurements=[]
        for trial in range(3):
            g=t.Guest()
            try:
                g.until('ccnuos> '); g.send('input_count\r'); g.until('INPUT COUNT READY')
                g.p.stdin.write(b'x'*200); g.p.stdin.flush()
                time.sleep(.3); g.send('\n'); output=g.until('ccnuos> ')
                import re
                m=re.search(r'INPUT COUNT bytes=(\d+) calls=(\d+)',output); assert m,output
                received,calls=map(int,m.groups()); assert 0<=received<=200
                measurements.append(dict(sent=200,received=received,lost=200-received,read_calls=calls))
                g.send('exit\r'); g.p.wait(timeout=15)
            finally:
                g.close(); (E/f'exercise-{variant}-{trial}.log').write_bytes(g.data)
        results[variant]={'scratch':str(dest),'trials':measurements}
    (E/'exercises.json').write_text(json.dumps(results,indent=2)+'\n')
    print(json.dumps(results,indent=2))
if __name__=='__main__': main()
