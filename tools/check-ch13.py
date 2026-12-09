#!/usr/bin/env python3
"""One-command local ch13 acceptance; no git writes and no persistent disk reuse."""
import ch12_env  # noqa: F401
import hashlib,json,re,subprocess,sys
from pathlib import Path
ROOT=Path(__file__).resolve().parents[1]
OUT=ROOT/'docs/ch13-evidence'
def main():
    OUT.mkdir(parents=True,exist_ok=True)
    assert subprocess.check_output(['git','branch','--show-current'],cwd=ROOT,text=True).strip()=='ch13'
    assert not (ROOT/'os/src/loader.rs').exists()
    assert not (ROOT/'os/src/link_app.S').exists()
    sources=[ROOT/'os/build.rs',*list((ROOT/'os/src').rglob('*.rs'))]
    for p in sources:
        assert all(t not in p.read_text()for t in ['.incbin','include_bytes!','link_app.S'])
    for name,args in [
        ('test',['tools/test-ch13.py']),
        ('verify-release',['tools/verify-ch13.py','--mode','release']),
        ('verify-debug',['tools/verify-ch13.py','--mode','debug']),
        ('exercise',['tools/exercise-ch13.py']),
        ('grade',['tools/grade-ch13.py']),
    ]:
        p=subprocess.run([sys.executable,*args],cwd=ROOT,capture_output=True,text=True)
        (OUT/(name+'.log')).write_text(p.stdout+p.stderr)
        print(p.stdout,p.stderr,end='');p.check_returncode()
    grade=json.loads((OUT/'grade.json').read_text());assert grade['pass']
    summary={'grade':grade,'qemu':{},'host_tests':{},'artifacts':{}}
    for mode in ['release','debug']:
        summary['qemu'][mode]=json.loads((OUT/(mode+'-summary.json')).read_text())
        log=(OUT/('host-test-'+mode+'.log')).read_text()
        summary['host_tests'][mode]=[int(n)for n in re.findall(r'test result: ok\. (\d+) passed',log)]
        kernel=ROOT/f'os/target/riscv64gc-unknown-none-elf/{mode}/os.bin'
        summary['artifacts'][mode]={'bytes':kernel.stat().st_size,'sha256':hashlib.sha256(kernel.read_bytes()).hexdigest()}
    summary['cache']=json.loads((OUT/'cache-comparison.json').read_text())
    for r in summary['cache']:r['hit_percent']=round(100*r['hits']/(r['hits']+r['misses']),2)
    (OUT/'verification-summary.json').write_text(json.dumps(summary,indent=2,ensure_ascii=False))
    versions=[]
    for cmd in [['rustc','--version'],['cargo','--version'],['qemu-system-riscv64','--version'],['git','rev-parse','HEAD']]:
        versions.append(' '.join(cmd)+'\n'+subprocess.check_output(cmd,cwd=ROOT,text=True))
    (OUT/'versions.log').write_text('\n'.join(versions))
    subprocess.run(['git','diff','--check'],cwd=ROOT,check=True)
    print('CH13 VERIFIED: host tests, release/debug × MMIO v1/v2 × two boots, corruption rejection, cache comparison, unchanged grader.')
if __name__=='__main__':main()
