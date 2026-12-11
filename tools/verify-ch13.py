#!/usr/bin/env python3
"""Reproducible real-device chapter13 acceptance, never touches fs.img."""
import ch12_env  # noqa: F401
from ch13_image import Image
import argparse,hashlib,json,os,select,subprocess,tempfile,time
from pathlib import Path
ROOT=Path(__file__).resolve().parents[1]
def boot(kernel,disk,modern,commands=('exit',),timeout=60):
    cmd=['qemu-system-riscv64','-machine','virt','-nographic','-bios','default','-kernel',str(kernel),'-global',f'virtio-mmio.force-legacy={"false"if modern else "true"}']
    if disk is not None:cmd+=['-drive',f'file={disk},if=none,format=raw,id=ch13','-device','virtio-blk-device,drive=ch13']
    p=subprocess.Popen(cmd,stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.STDOUT)
    assert p.stdout is not None and p.stdin is not None
    output=b'';sent=0;end=time.monotonic()+timeout
    while p.poll()is None and time.monotonic()<end:
        ready,_,_=select.select([p.stdout],[],[],.05)
        if ready:output+=os.read(p.stdout.fileno(),65536)
        if sent<len(commands) and output.count(b'ccnuos> ')>sent:
            for b in (commands[sent]+'\n').encode():p.stdin.write(bytes([b]));p.stdin.flush();time.sleep(.002)
            sent+=1
    timed=p.poll()is None
    if timed:p.kill()
    output+=p.communicate()[0]
    return output.decode(errors='replace'),timed,cmd

def main():
    ap=argparse.ArgumentParser();ap.add_argument('--mode',default='release');ap.add_argument('--out',type=Path);a=ap.parse_args()
    out=a.out or ROOT/'docs/ch13-evidence';out.mkdir(parents=True,exist_ok=True)
    work=Path(tempfile.mkdtemp(prefix='ch13-'+a.mode+'-',dir=os.environ['TMPDIR']))
    kernel=ROOT/f'os/target/riscv64gc-unknown-none-elf/{a.mode}/os.bin';user=ROOT/f'user/target/riscv64gc-unknown-none-elf/{a.mode}'
    kernel_bytes=kernel.read_bytes();elfs=sorted(user.glob('*.elf'));assert elfs
    assert all(p.read_bytes()not in kernel_bytes for p in elfs),'embedded user ELF'
    summary={'mode':a.mode,'scratch':str(work),'kernel_bytes':len(kernel_bytes),'all_user_elfs_absent':len(elfs),'boots':[]}
    for modern in (False,True):
        disk=work/f'v{2 if modern else 1}.img'
        subprocess.run(['cargo','run','--quiet','--manifest-path',str(ROOT/'easy-fs-fuse/Cargo.toml'),'--',str(disk),str(user)],check=True,cwd=ROOT)
        before=(disk.stat().st_mtime_ns,hashlib.sha256(disk.read_bytes()).hexdigest())
        subprocess.run(['python3','tools/ensure-ch13-image.py',str(disk),str(user)],check=True,cwd=ROOT)
        assert before==(disk.stat().st_mtime_ns,hashlib.sha256(disk.read_bytes()).hexdigest())
        refused=subprocess.run(['cargo','run','--quiet','--manifest-path',str(ROOT/'easy-fs-fuse/Cargo.toml'),'--',str(disk),str(user)],capture_output=True)
        assert refused.returncode!=0
        assert before==(disk.stat().st_mtime_ns,hashlib.sha256(disk.read_bytes()).hexdigest())
        # A changed build must be refused, without altering even mtime.
        stale=work/f'stale-{modern}';stale.mkdir()
        p=elfs[0];(stale/p.name).write_bytes(p.read_bytes()+b'changed')
        refused=subprocess.run(['python3','tools/ensure-ch13-image.py',str(disk),str(stale)],cwd=ROOT,capture_output=True)
        assert refused.returncode!=0 and b'Disk NOT modified' in refused.stderr
        assert before==(disk.stat().st_mtime_ns,hashlib.sha256(disk.read_bytes()).hexdigest())
        old=None
        for count,commands in enumerate((['17write','16cat','fscheck','12words > out.txt','12words >> out.txt','12words | 13upper > pipe.txt','notfound','08bad_instruction','09bad_address','10bad_kernel_write','00hello_world','18ls','exit'],['16cat','18ls','15pipetest','12words | 13upper | 14wc','exit']),1):
            text,timed,cmd=boot(kernel,disk,modern,commands)
            (out/f'{a.mode}-v{2 if modern else 1}-boot{count}.log').write_text(text)
            assert not timed and '[KERNEL PANIC]'not in text and '[用户程序 panic]'not in text,text[-4000:]
            for forbidden in ['说明内核没拦住我', '说明写成功了', '说明内存隔离没生效']:
                assert forbidden not in text
            if count == 1:
                assert 'later LOAD rejection preserved running program' in text
                assert text.count('old token, frames and heap unchanged') == 2
            assert f'第 {count} 次启动'in text and '无泄漏'in text and '差值 0 B'in text,text[-4000:]
            files=Image(disk).files();assert int.from_bytes(files['bootcount'],'little')==count
            assert files['readme.txt'].startswith(b'CCNUOS file system works.\nwritten at ')
            words=b'hello from ccnuos\npipes connect processes\neverything is a file\n'
            assert files['pipe.txt']==words.upper()
            assert files['out.txt']==words*2
            assert all(files[p.stem] == p.read_bytes() for p in elfs)
            assert files['offset.txt']==b'new'
            if old:assert files['readme.txt']==old['readme.txt'] and files['out.txt']==old['out.txt'] and files['pipe.txt']==old['pipe.txt']
            else:assert '[fscheck]'in text and 'crosspage listdir PASS'in text and '退出码 127'in text and '现在我要 exit(0)'in text
            old=files
            summary['boots'].append({'version':2 if modern else 1,'count':count,'command':cmd,'files':len(files),'readme_hex':files['readme.txt'].hex(),'out_sha256':hashlib.sha256(files['out.txt']).hexdigest(),'pipe_sha256':hashlib.sha256(files['pipe.txt']).hexdigest()})
            print(a.mode,'v2'if modern else 'v1','boot',count,'PASS')
    text,timed,_=boot(kernel,None,True,())
    (out/f'{a.mode}-no-disk.log').write_text(text)
    assert not timed and 'initproc 已创建'not in text and '[KERNEL PANIC]'not in text
    summary['rejected_images']=[]
    for modern in (False,True):
        for damage in ('magic','root-size','truncated'):
            image=work/f'reject-{int(modern)}-{damage}.img'
            data=bytearray(disk.read_bytes())
            if damage=='magic':data[:4]=b'bad!'
            elif damage=='root-size':data[1024:1028]=b'\xff'*4
            else:data=data[:512]
            image.write_bytes(data);before=hashlib.sha256(data).hexdigest()
            text,timed,_=boot(kernel,image,modern,())
            (out/f'{a.mode}-reject-v{2 if modern else 1}-{damage}.log').write_text(text)
            assert not timed and '[KERNEL PANIC]'not in text and 'initproc 已创建'not in text
            assert hashlib.sha256(image.read_bytes()).hexdigest()==before
            summary['rejected_images'].append(dict(version=2 if modern else 1,damage=damage,sha256_unchanged=before))
    (out/f'{a.mode}-summary.json').write_text(json.dumps(summary,indent=2,ensure_ascii=False))
    print('evidence:',out)
if __name__=='__main__':main()
