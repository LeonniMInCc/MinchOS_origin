#!/usr/bin/env python3
"""Re-run chapter 16 exercises 1–4 without touching the personal disk or build tree."""
import argparse
import difflib
import json
import re
import shutil
import subprocess
from pathlib import Path
from ch16_runtime import build, capture, check, digest, isolated
from ch13_image import Image

MUST = ['仍是 0xf00d', '退出码 42', '副本独立、退出码可回收']
MUST_NOT = ['[用户程序 panic]', '[KERNEL PANIC]', '子进程改动串到父进程了', '退出码没传对', '串口输入缓冲区溢出']
PAYLOAD = 'CH16-PERSIST-v1:' + 'X' * 47


def mutate(source, evidence, label, relative, replacements):
    path = source / relative
    old = path.read_text()
    new = old
    for before, after, count in replacements:
        assert new.count(before) == count, (relative, before, new.count(before))
        new = new.replace(before, after)
    path.write_text(new)
    (evidence / f'{label}.patch').write_text(''.join(difflib.unified_diff(old.splitlines(True), new.splitlines(True), fromfile=relative, tofile=relative)))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--root', type=Path, default=Path(__file__).resolve().parents[1])
    parser.add_argument('--evidence', type=Path)
    args = parser.parse_args()
    root = args.root.resolve()
    out = (args.evidence or root / 'docs/ch16-evidence').resolve()
    out.mkdir(parents=True, exist_ok=True)
    personal = root / 'fs.img'
    before = digest(personal) if personal.exists() else None
    summary = {'personal_disk_before': before, 'exercises': {}}
    try:
        source = isolated(root, 'control')
        kernel, disk = build(source, out, 'exercise-control')
        text, _ = capture(out, 'extra-fork-semantics', kernel, disk, ['11forktest'] * 5 + ['forkbench', 'exit'])
        check(text, must=MUST, must_not=MUST_NOT)
        parents = re.findall(r'父进程的 MARK @ (0x[0-9a-f]+) 仍是 (0x[0-9a-f]+)', text)
        children = re.findall(r'子进程 pid=(\d+)，fork 返回 0，把 MARK @ (0x[0-9a-f]+) 改成 (0x[0-9a-f]+)', text)
        reaped = re.findall(r'父进程回收了 pid (\d+)，退出码 42', text)
        assert len(parents) == len(children) == len(reaped) == 5
        assert all(pa == ca and pv == '0xf00d' and cv == '0xbeef' and pid == rp
                   for (pa, pv), (pid, ca, cv), rp in zip(parents, children, reaped))
        summary['exercises']['1'] = dict(passed=True, must=MUST, must_not=MUST_NOT, semantic_pairs=5)
        for test in ('timing', 'bench'):
            r = subprocess.run(['python3', str(root / f'tools/test_ch16_{test}.py'), str(out / 'extra-fork-semantics.log')], capture_output=True, text=True)
            (out / f'fork-{test}-green.log').write_text(r.stdout+r.stderr+f'\nexit={r.returncode}\n')
            r.check_returncode()
        times = [int(x) for x in re.findall(r'FORK_TIME ticks=(\d+)', text)]
        batches = [dict(round=int(a), forks=32, elapsed_ms=int(b), copy_ms=int(c), bytes=262144, checksum=int(d))
                   for a,b,c,d in re.findall(r'FORKBENCH round=(\d+) forks=32 elapsed_ms=(\d+) copy_ms=(\d+) bytes=262144 checksum=(\d+)', text)]
        summary['exercises']['4'] = dict(passed=True, tick_ns=1000000, clock='10 MHz QEMU virt time, syscall truncates to ms', emulator='QEMU TCG', single_fork_ms=times, batches=batches,
            cow_untouched_payload_bytes_per_fork=524288,
            cow_conservative_full_page_bytes_per_fork=516096,
            cow_conservative_copy_proxy_ms=[(516096/262144)*b["copy_ms"]/256 for b in batches],
            cow_copy_proxy_ms_per_512KiB=[2*b['copy_ms']/256 for b in batches],
            copy_iterations=256,
            cow_copy_proxy_quantization_bounds_ms=[[(516096/262144)*max(0,b['copy_ms']-1)/256, (516096/262144)*(b['copy_ms']+1)/256] for b in batches],
            cow_guaranteed_time_saving_ms=0,
            caveat='No COW implemented: no measured speedup. 512 KiB DATA+COPY untouched by child; stack, trapcontext, page tables excluded. Copy proxy is user sequential copy, not kernel timing; locality/allocation differ. Fork/wait batches include scheduler, child exit logging and reclamation. Timed 11forktest interval includes syscall clock reads and possible scheduling; printing occurs afterward. Each interval quantization error <1 ms; copy estimates are hypotheses, not promised net gains.')
        frame = isolated(root, 'frame-drop')
        mutate(frame, out, 'mutation-frame-drop', 'os/src/mm/frame_allocator.rs', [('        frame_dealloc(self.ppn);','        // exercise mutation: retain frame without reclaiming\n        let _ = self.ppn;',1)])
        fk, fd = build(frame, out, 'mutation-frame-drop')
        ft, _ = capture(out, 'mutation-frame-drop', fk, fd, [], clean=False, boot_failure=True)
        check(ft, must=['[KERNEL PANIC]', '回收的页帧没有被优先复用'], must_not=['ccnuos> '])
        summary['exercises']['2'] = dict(passed=True, first_case=1, first_alarm='boot frame_test: 回收的页帧没有被优先复用', note='Fails before shell and before shutdown global leak assertion; no boot selftests disabled.')
        nosync = isolated(root, 'no-sync')
        # clear_cache itself calls sync and Drop also flushes: remove the shutdown cleanup
        # call as well, not the cache implementation. Its retained heap is expected here.
        mutate(nosync, out, 'mutation-no-sync', 'os/src/task/processor.rs', [
            ('                crate::fs::sync();', '                // exercise: no deadlock sync', 1),
            ('            crate::fs::sync();', '            // exercise: no normal sync', 1),
            ('            easy_fs::sync_all_blocks();', '            // exercise: no global sync', 1),
            ('            crate::fs::clear_cache();', '            // exercise: keep dirty cache alive; clear_cache would sync', 1)])
        nk, nd = build(nosync, out, 'mutation-no-sync')
        persistence = []
        for label, k, pristine, mutated in [('control', kernel, disk, False), ('mutation', nk, nd, True)]:
            for deadlock in (False, True):
                path = pristine.parent / f'{label}-{deadlock}.img'
                shutil.copyfile(pristine, path)
                name = f'exercise-persist-{label}-' + ('deadlock' if deadlock else 'normal')
                # Seed the existing file/block through an orderly boot: the mutation
                # tests content writeback, not partial directory-creation crash recovery.
                capture(out, name+'-seed', kernel, path, ['17write', 'exit'])
                cmd = ['persistdead'] if deadlock else ['persist16','exit']
                first, _ = capture(out, name+'-write', k, path, cmd, deadlock=deadlock, clean=not mutated)
                check(first, must=['PERSIST_SAME bytes=64 eof=0 verified=64'], must_not=['PERSIST_BAD', '[KERNEL PANIC]', '[用户程序 panic]'])
                check(first, must=['死锁：就绪队列已空'] if deadlock else ['就绪队列已空，全部进程执行完毕'])
                on_disk = Image(path).files()['readme.txt']
                expected = (PAYLOAD + '\n').encode()
                assert (on_disk == expected) != mutated, (name, on_disk)
                second, _ = capture(out, name+'-read', kernel, path, ['16cat','exit'])
                after_reboot = Image(path).files()['readme.txt']
                assert on_disk == after_reboot, 'read-only boot must preserve file bytes'
                try:
                    check(second.replace('\r\n', '\n'), must=[PAYLOAD + '\n', 'cat: 共 64 字节'], must_not=['PERSIST_BAD'])
                    persisted, failure = True, None
                except AssertionError as error:
                    persisted, failure = False, str(error)
                assert persisted != mutated, (name, persisted)
                (out / (name+'-assertion.log')).write_text('PASS exact persisted bytes' if persisted else 'EXPECTED RED: '+str(failure))
                persistence.append(dict(label=label, deadlock=deadlock, same_run_exact=True, persisted=persisted, expected_assertion_failed=mutated, failure=failure, disk_bytes_hex=on_disk.hex(), expected_bytes_hex=expected.hex(), reboot_exact_unchanged=True, log=name))
        summary['exercises']['3'] = dict(passed=True, runs=persistence)
    finally:
        after = digest(personal) if personal.exists() else None
        summary['personal_disk_after'] = after
        summary['personal_disk_unchanged'] = before == after
        (out / 'exercise-results.json').write_text(json.dumps(summary, ensure_ascii=False, indent=2))
        assert before == after, 'personal fs.img changed'
    print(json.dumps(summary, ensure_ascii=False, indent=2))

if __name__ == '__main__':
    main()
