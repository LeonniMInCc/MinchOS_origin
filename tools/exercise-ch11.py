#!/usr/bin/env python3
"""Mutate scratch copies only; observe actual hangs/order/failure rollback."""
from pathlib import Path
import importlib.util,json,os,shutil,subprocess,tempfile
ROOT=Path(__file__).resolve().parents[1]
E=ROOT/'docs/ch11-evidence'
def load(name):
    spec=importlib.util.spec_from_file_location(name,ROOT/('tools/'+name+'.py'))
    assert spec and spec.loader
    m=importlib.util.module_from_spec(spec);spec.loader.exec_module(m);return m
v=load('verify-ch11');t=load('test-ch11')
def copy(name):
    d=Path(tempfile.mkdtemp(prefix='ch11-'+name+'-',dir=os.environ.get('TMPDIR','/home/dynamit/.hermes/cache/scratch')))
    for folder in ['os','user']:
        shutil.copytree(ROOT/folder,d/folder,ignore=shutil.ignore_patterns('target','link_app.S'))
    (d/'tools').mkdir();shutil.copy2(ROOT/'tools/build-user.py',d/'tools/build-user.py')
    for name in ['Makefile','rust-toolchain.toml']:shutil.copy2(ROOT/name,d/name)
    return d
def main():
    results={}
    for variant in ['parent-omit','child-omit','ring4096','fork-fail','pipe-fail']:
        d=copy(variant)
        path=d/'user/src/bin/user_shell.rs';text=path.read_text()
        if variant=='parent-omit':text=text.replace('close_all(); // PARENT ORIGINALS:','// close_all(); // PARENT ORIGINALS:')
        if variant=='child-omit':text=text.replace('close_all(); // CHILD ORIGINALS:','// close_all(); // CHILD ORIGINALS:')
        if variant=='fork-fail':text=text.replace('let pid = fork();','let pid = if i == 1 { -1 } else { fork() };',1)
        if variant=='pipe-fail':text=text.replace('if pipe(pair) < 0 {','if made == 1 || pipe(pair) < 0 {',1)
        path.write_text(text)
        if variant=='ring4096':
            path=d/'os/src/pipe_ring.rs';path.write_text(path.read_text().replace('RING_SIZE: usize = 32','RING_SIZE: usize = 4096'))
        with (E/(variant+'-build.log')).open('w') as f:
            subprocess.run(['make','build'],cwd=d,env=v.env,stdout=f,stderr=subprocess.STDOUT,check=True,timeout=180)
        t.m.ROOT=d;g=t.Guest()
        try:
            g.until('ccnuos> ')
            if variant in ['parent-omit','child-omit']:
                g.send('12words | 14wc\r')
                try:g.until('ccnuos> ',timeout=4)
                except AssertionError as error:
                    assert 'timeout waiting' in str(error)
                    assert b'PANIC' not in g.data
                    results[variant]={'observed':'timeout 4s, no prompt after pipeline','scratch':str(d)}
                else:raise AssertionError('mutation did not hang')
            elif variant=='ring4096':
                out=g.command('15pipetest')
                p=out.index('写完了，返回 52');c=out.index('[管道·子] 收到')
                assert p<c
                results[variant]={'observed':'writer completed before first child receive','scratch':str(d)}
                g.send('exit\r');g.until('堆元数据也与启动基线完全一致，无泄漏')
            else:
                out=g.command('12words | 13upper | 14wc');assert 'failed' in out
                assert 'U 态' in g.command('00hello_world')
                g.send('exit\r');g.until('堆元数据也与启动基线完全一致，无泄漏')
                results[variant]={'observed':'failure recovered, hello runs, frame/heap/PID audit passed','scratch':str(d)}
        finally:g.close();(E/(variant+'.log')).write_bytes(g.data)
    (E/'exercises.json').write_text(json.dumps(results,indent=2)+'\n')
    print(json.dumps(results,indent=2))
if __name__=='__main__':main()
