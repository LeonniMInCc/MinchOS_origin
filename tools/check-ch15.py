#!/usr/bin/env python3
"""Run chapter 15 verification, or audit its saved raw evidence with --audit."""
import ch12_env  # noqa: F401
import argparse
from collections import Counter
import hashlib
import json
from pathlib import Path
import re
import statistics
import subprocess
import sys

from trace_model import fold_gaps, parse

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / 'docs/ch15-evidence'


def load(name):
    return json.loads((OUT / name).read_text())


def save(name, data):
    (OUT / name).write_text(json.dumps(data, ensure_ascii=False, indent=2) + '\n')


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def sources():
    names = subprocess.check_output(['git', 'ls-files', '-co', '--exclude-standard', '--',
                                     'os', 'user', 'easy-fs', 'easy-fs-fuse', 'tools', 'Makefile'],
                                    cwd=ROOT, text=True).splitlines()
    return {p: sha(ROOT / p) for p in sorted(set(names))
            if (ROOT / p).is_file() and '/target/' not in p and '/__pycache__/' not in p
            and p != 'os/src/link_app.S'}


def model(name, status='ok'):
    text = (OUT / name).read_text()
    result = parse(text)
    assert result['complete'] and result['status'] == status, (name, result['status'])
    assert not result['warnings'] if status == 'ok' else result['warnings'], (name, result['warnings'])
    assert '[KERNEL PANIC]' not in text and '[用户程序 panic]' not in text, name
    return result


def same_stats(expected, actual, name):
    for key in ['events', 'event_bytes', 'duration_us', 'scheduled_us', 'idle_us',
                'kinds', 'reasons', 'emit_us']:
        assert expected[key] == actual[key], (name, key, expected[key], actual[key])


def same_capture(browser, demo, html):
    assert browser.get('report_sha256') == hashlib.sha256(html.encode()).hexdigest(), 'report changed; repeat browser checks'
    for view in ('desktop', 'export'):
        assert browser[view]['events'] == demo['stats']['events'], (view, 'event count')
        assert browser[view]['processes'] == len(demo['processes']), (view, 'process count')
    assert browser['export']['complete'] == demo['complete']
    assert browser['export']['status'] == demo['status']


def audit():
    assert load('source-sha256.json') == sources(), 'sources changed; rerun make verify-ch15'
    grade = load('grade.json')
    assert grade['pass'] and grade['failed_checks'] == 0
    assert grade['earned'] == grade['total'] == 25
    provenance = load('grader-provenance.json')
    for name, expected in provenance['sha256'].items():
        data = subprocess.check_output(['git', 'show', f'{provenance["ref"]}:{name}'], cwd=ROOT)
        assert hashlib.sha256(data).hexdigest() == expected
    artifacts = {}
    for mode in ['release', 'debug']:
        path = ROOT / f'os/target/riscv64gc-unknown-none-elf/{mode}/os.bin'
        binary = path.read_bytes()
        if mode == 'release':
            assert b'@EV' not in binary, mode
        artifacts[mode] = {'sha256': sha(path), 'bytes': len(binary)}
    assert provenance['kernel_sha256'] == artifacts['release']['sha256']

    tests = load('tests.json')
    assert len(tests) == 27 and all(c['returncode'] == 0 for c in tests), len(tests)
    host = {}
    for mode in ['release', 'debug']:
        host[mode] = {}
        for kind in ['host-test-easy-fs', 'host-test-easy-fs-fuse', 'elf-test']:
            text = (OUT / f'{kind}-{mode}.log').read_text()
            counts = list(map(int, re.findall(r'test result: ok\. (\d+) passed', text)))
            assert counts and 'FAILED' not in text, (kind, mode)
            host[mode][kind] = counts
        assert sum(host[mode]['host-test-easy-fs']) >= 18
        assert sum(host[mode]['elf-test']) > 0
        for crate in ['easy-fs', 'easy-fs-fuse', 'os', 'user']:
            text = (OUT / f'clippy-{crate}-{mode}.log').read_text()
            assert 'Finished' in text and 'error:' not in text and 'warning:' not in text

    matrix = load('runtime-matrix.json')
    assert len(matrix) == 8
    for name, row in matrix.items():
        deadlock = name.endswith('-deadlock')
        assert row['returncode'] in ((0, 1) if deadlock else (0,)), name
        result = model(name + '.log', 'deadlock' if deadlock else 'ok')
        same_stats(row['stats'], result['stats'], name)
        if deadlock:
            assert any(c['end'] is None for c in result['calls']), name
        else:
            assert {'io', 'child', 'lock'} <= set(row['blocks']), name
            assert {'return', 'replace', 'terminated'} <= set(row['syscall_phases']), name
            assert row['pid_reuses'] >= 2 and row['frame_peak'] > row['memory']['baseline']['used']
            assert result['memory']['baseline']['used'] == result['memory']['final']['used']
    off = load('trace-off.json')
    assert len(off) == 4
    for name, row in off.items():
        text = (OUT / f'{name}.log').read_text()
        assert row['returncode'] == 0 and '@EV' not in text and '你好，我是跑在 U 态的第一个用户程序' in text
        assert row['kernel_sha256'] == artifacts['release']['sha256']

    demo = model('trace.log')
    exported = load('trace.json')
    assert demo == exported, 'trace.json is stale'
    html = (ROOT / 'docs/trace.html').read_text()
    embedded = html.split('<script id="trace-data" type="application/json">', 1)[1].split('</script>', 1)[0]
    embedded_model = json.loads(embedded)
    embedded_model.pop('source')
    assert embedded_model == demo, 'trace.html is stale'
    assert 'https://' not in html and 'http://' not in html.replace('http://www.w3.org/2000/svg', '')
    browser = load('browser.json')
    same_capture(browser, demo, html)
    assert all(c['ok'] for c in browser['desktop']['checks'])
    assert not browser['mobile']['overflow'] and not browser['mobile']['errors']
    assert not browser['desktop_final']['overflow'] and not browser['desktop_final']['consoleErrors']
    assert browser['desktop_final']['axisLabelsFit']
    assert browser['export']['events'] == browser['desktop']['events']
    assert browser['export']['complete']
    assert browser['template_sha256'] == sha(ROOT / 'tools/trace_view.html'), 'viewer changed; repeat browser checks'
    assert browser['parser_sha256'] == sha(ROOT / 'tools/trace_model.py'), 'parser changed; repeat browser checks'
    assert browser['checks_sha256'] == sha(ROOT / 'tools/trace_browser_checks.js'), 'browser assertions changed'
    assert browser['mobile']['independent']
    downloaded = load('downloads/ccnuos-trace.json')
    assert downloaded.pop('source') == 'trace.log'
    assert downloaded == demo, 'downloaded JSON differs from the tested report'
    for name, digest in browser['screenshots'].items():
        assert sha(OUT / name) == digest, ('screenshot changed', name)

    switches = load('switches.json')
    switch_summary = {}
    for tick, rows in switches.items():
        assert len(rows) == 3
        for i, row in enumerate(rows):
            result = model(f'slice-{tick}ms-{i}.log')
            selected = {p['uid'] for p in result['processes'] if p['name'] == '19philosophers'}
            reasons = Counter(run['reason'] for p in result['processes'] if p['uid'] in selected
                              for run in p['runs'])
            assert dict(reasons) == row['reasons'] and result['tick_us'] == int(tick) * 1000
        switch_summary[tick] = {
            'preempt': [r['preempt'] for r in rows],
            'yield': [r['voluntary_yield'] for r in rows],
            'preempt_share': [r['preempt_share_of_preempt_and_yield'] for r in rows],
        }
    folds = {str(t): {'count': len(fold_gaps(demo['idle'], t)),
                      'original_us': sum(b - a for a, b in fold_gaps(demo['idle'], t))}
             for t in [15000, 1000, 0]}
    assert folds['15000']['count'] > 0 and folds['1000']['count'] > folds['15000']['count']
    assert folds['0']['count'] == 0
    frames = demo['frames']
    assert frames and demo['memory']['baseline']['used'] == demo['memory']['final']['used']
    assert frames[-1]['used'] == demo['memory']['final']['used']
    for previous, current in zip(frames, frames[1:]):
        assert current['used'] - previous['used'] == (1 if current['op'] == 'alloc' else -1)
    calls = demo['calls']
    assert calls and all(c['wall_us'] >= c['scheduled_us'] >= 0 and c['offcpu_us'] >= 0 for c in calls)
    assert all(c['wall_us'] == c['scheduled_us'] + c['offcpu_us'] for c in calls)
    assert any(c['phase'] == 'terminated' for c in calls)

    observer = load('observer.json')
    observations = {}
    for kind, rows in observer.items():
        assert len(rows) == 3
        elapsed, missed = [], []
        for i, row in enumerate(rows):
            text = (OUT / f'observer-{kind}-{i}.log').read_text()
            line = re.search(r'\[observer\] calls=(\d+) elapsed_ms=(\d+) deadline_ms=(\d+) missed=(\d+)', text)
            assert row['returncode'] == 0 and line, (kind, i)
            assert int(line[1]) == 1024 and int(line[3]) == 30
            assert int(line[4]) == int(int(line[2]) > 30)
            assert row['elapsed_ms'] == int(line[2]) and row['missed'] == bool(int(line[4]))
            elapsed.append(int(line[2])); missed.append(bool(int(line[4])))
            if kind == 'off':
                assert '@EV' not in text and not int(line[4])
            else:
                same_stats(row['trace'], model(f'observer-{kind}-{i}.log')['stats'], f'{kind}-{i}')
                assert int(line[4])
        observations[kind] = {'calls': 1024, 'deadline_ms': 30, 'elapsed_ms': elapsed, 'missed': missed,
                              'median_elapsed_ms': statistics.median(elapsed),
                              'median_host_seconds': statistics.median(r['host_seconds'] for r in rows)}
    assert max(observations['off']['elapsed_ms']) < min(observations['basic']['elapsed_ms'])
    assert max(observations['basic']['elapsed_ms']) < min(observations['detail']['elapsed_ms'])
    basic = observer['basic'][0]['trace']; detail = observer['detail'][0]['trace']
    exercises = {'blocks': dict(Counter(b['reason'] for p in demo['processes'] for b in p['blocks'])),
                 'switches': switch_summary, 'folds': folds,
                 'frames': {'baseline': demo['memory']['baseline']['used'],
                            'peak': max(f['used'] for f in frames),
                            'final': demo['memory']['final']['used'], 'events': len(frames)},
                 'syscalls': {'paired': len(calls), 'exit_terminal': sum(c['phase'] == 'terminated' for c in calls),
                              'basic_sys_events': basic['kinds']['sys'],
                              'detail_sys_events': detail['kinds']['sys'],
                              'sys_event_ratio': detail['kinds']['sys'] / basic['kinds']['sys'],
                              'all_event_ratio': detail['events'] / basic['events'],
                              'event_byte_ratio': detail['event_bytes'] / basic['event_bytes'],
                              'emit_us_ratio': detail['emit_us'] / basic['emit_us']},
                 'observer': observations}
    save('exercises.json', exercises)
    summary = {'grade': grade, 'artifacts': artifacts, 'host_tests': host, 'test_stages': len(tests),
               'runtime_combinations': len(matrix), 'trace_off_cases': len(off),
               'demo_stats': demo['stats'], 'demo_processes': len(demo['processes']),
               'browser_checks': len(browser['desktop']['checks']), 'exercises': exercises}
    subprocess.run(['git', 'diff', '--check'], cwd=ROOT, check=True)
    save('verification-summary.json', summary)
    print(json.dumps({k: v for k, v in summary.items() if k not in ['grade', 'demo_stats', 'exercises']},
                     ensure_ascii=False, indent=2))


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument('--audit', action='store_true', help='audit saved evidence without rebuilding')
    args = ap.parse_args()
    assert subprocess.check_output(['git', 'branch', '--show-current'], cwd=ROOT, text=True).strip() == 'ch15'
    OUT.mkdir(parents=True, exist_ok=True)
    if not args.audit:
        steps = [('test', [sys.executable, 'tools/test-ch15.py']),
                 ('runtime', [sys.executable, 'tools/verify-ch15.py']),
                 ('observer', [sys.executable, 'tools/observer-ch15.py']),
                 ('trace', [sys.executable, 'tools/trace-ch15.py']),
                 ('grade', [sys.executable, 'tools/grade-ch15.py']),
                 ('cdp-stream', ['node', 'tools/test_browser_stream.mjs']),
                 ('browser', ['node', 'tools/browser-ch15.mjs'])]
        for name, command in steps:
            print(name, flush=True)
            proc = subprocess.run(command, cwd=ROOT, capture_output=True, text=True)
            (OUT / f'run-{name}.log').write_text(proc.stdout + proc.stderr)
            print(proc.stdout + proc.stderr, end='', flush=True)
            proc.check_returncode()
        save('source-sha256.json', sources())
    audit()


if __name__ == '__main__':
    main()
