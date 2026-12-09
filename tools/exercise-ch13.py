#!/usr/bin/env python3
"""Compare ten real cat executions with 16/4 cache entries in scratch only."""
import ch12_env  # noqa: F401
import hashlib,importlib.util,json,os,re,shutil,subprocess,tempfile
from pathlib import Path
from ch13_image import Image
ROOT=Path(__file__).resolve().parents[1]
spec=importlib.util.spec_from_file_location('verify',ROOT/'tools/verify-ch13.py');assert spec and spec.loader
verify=importlib.util.module_from_spec(spec);spec.loader.exec_module(verify)
def main():
    work=Path(tempfile.mkdtemp(prefix='ch13-cache-',dir=os.environ['TMPDIR']))
    out=ROOT/'docs/ch13-evidence';out.mkdir(exist_ok=True)
    sysroot=Path(subprocess.check_output(['rustc','--print','sysroot'],text=True).strip())
    objcopy=next(sysroot.glob('lib/rustlib/*/bin/llvm-objcopy'))
    results=[]
    for limit in [16,4]:
        source=work/str(limit)
        for crate in ['os','easy-fs']:
            shutil.copytree(ROOT/crate,source/crate,ignore=shutil.ignore_patterns('target'))
        path=source/'easy-fs/src/lib.rs'
        text=path.read_text();assert text.count('pub const CACHE_LIMIT: usize = 16;')==1
        path.write_text(text.replace('pub const CACHE_LIMIT: usize = 16;',f'pub const CACHE_LIMIT: usize = {limit};'))
        p=subprocess.run(['cargo','build','--release'],cwd=source/'os',capture_output=True,text=True)
        (out/f'cache-{limit}-build.log').write_text(p.stdout+p.stderr);p.check_returncode()
        elf=source/'os/target/riscv64gc-unknown-none-elf/release/os';kernel=elf.with_suffix('.bin')
        subprocess.run([str(objcopy),'--strip-all',str(elf),'-O','binary',str(kernel)],check=True)
        disk=source/'test.img'
        subprocess.run(['cargo','run','--quiet','--manifest-path',str(ROOT/'easy-fs-fuse/Cargo.toml'),'--',str(disk),str(ROOT/'user/target/riscv64gc-unknown-none-elf/release')],check=True)
        text,timed,_=verify.boot(kernel,disk,True,['17write']+['16cat']*10+['exit'],timeout=120)
        (out/f'cache-{limit}.log').write_text(text)
        assert not timed and '[KERNEL PANIC]'not in text and '差值 0 B'in text
        assert text.count('cat: 共')==10,text[-4000:]
        matches=re.findall(r'filesystem block_cache_stats=CacheStats \{ hits: (\d+), misses: (\d+), evictions: (\d+) \}',text);assert len(matches)==2
        files=Image(disk).files();assert files['readme.txt'].startswith(b'CCNUOS file system works.\nwritten at ')
        results.append(dict(limit=limit,hits=int(matches[-1][0]),misses=int(matches[-1][1]),evictions=int(matches[-1][2]),readme_hex=files['readme.txt'].hex(),kernel_sha256=hashlib.sha256(kernel.read_bytes()).hexdigest()))
    assert results[1]['misses']>results[0]['misses'],results
    (out/'cache-comparison.json').write_text(json.dumps(results,indent=2));print(json.dumps(results,indent=2))
if __name__=='__main__':main()
