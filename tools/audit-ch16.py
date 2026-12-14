#!/usr/bin/env python3
"""Source inventory, NOT a safety proof or a Rust parser.

Scans crate-owned .rs files (including build scripts), excluding target/. Counts
macro definitions once, without expansion/cfg evaluation; excludes dependencies,
assembly and generated OUT_DIR code. SAFETY: or # Safety must occur in the
contiguous comment/attribute/blank lines immediately preceding a site. An inline
comment after the site is not accepted. Review obligations manually.
"""
import argparse
from collections import Counter
import json
from pathlib import Path
import re
import tomllib

CRATES = ("os", "user", "easy-fs", "easy-fs-fuse")


def mask_rust(source):
    # Preserve offsets/newlines while skipping comments and string/char literals.
    masked = list(source)
    comments = []
    i = 0
    while i < len(source):
        start = i
        comment = False
        if source.startswith('//', i):
            end = source.find('\n', i)
            i = len(source) if end < 0 else end
            comment = True
        elif source.startswith('/*', i):
            i += 2
            depth = 1
            while i < len(source) and depth:
                if source.startswith('/*', i):
                    depth += 1
                    i += 2
                elif source.startswith('*/', i):
                    depth -= 1
                    i += 2
                else:
                    i += 1
            comment = True
        else:
            raw = re.match(r'(?:br|cr|r)(#*)"', source[i:])
            normal = re.match(r'(?:b|c)?"', source[i:])
            char = re.match(r"(?:b)?'(?:\\(?:u\{[0-9a-fA-F_]+\}|x[0-9a-fA-F]{2}|.)|[^'\\\n])'", source[i:])
            if raw:
                terminator = '"' + raw[1]
                end = source.find(terminator, i + raw.end())
                i = len(source) if end < 0 else end + len(terminator)
            elif normal:
                i += normal.end()
                while i < len(source):
                    if source[i] == '\\':
                        i += 2
                    elif source[i] == '"':
                        i += 1
                        break
                    else:
                        i += 1
            elif char:
                i += char.end()
            else:
                i += 1
                continue
        if comment:
            comments.append((start, i, source[start:i]))
        for j in range(start, min(i, len(source))):
            if source[j] != '\n':
                masked[j] = ' '
    return ''.join(masked), comments


def unsafe_sites(source):
    masked, comments = mask_rust(source)
    lines = source.splitlines()
    code_lines = masked.splitlines()
    sites = []
    for match in re.finditer(r'\bunsafe\s+(\{|fn\b|impl\b|trait\b|extern\b)', masked):
        line = source.count('\n', 0, match.start())
        first = line
        while first > 0:
            prior = code_lines[first - 1].strip()
            if prior and not prior.startswith('#['):
                break
            first -= 1
        begin = sum(len(x) + 1 for x in lines[:first])
        notes = '\n'.join(text for start, end, text in comments
                          if begin <= start and end <= match.start())
        documented = bool(re.search(r'SAFETY\s*:|#\s+Safety\b', notes))
        sites.append({'line': line + 1, 'kind': 'block' if match[1] == '{' else match[1],
                      'documented': documented, 'code': lines[line].strip(), 'contract': notes})
    return sites


def audit(root):
    sites = []
    files = []
    versions = {}
    errors = []
    for crate in CRATES:
        manifest = tomllib.loads((root / crate / 'Cargo.toml').read_text())
        version = manifest['package']['version']
        versions[crate] = version
        if version != '1.0.0':
            errors.append(f'{crate}: release version is {version}, expected 1.0.0')
        for package in tomllib.loads((root / crate / 'Cargo.lock').read_text())['package']:
            if 'source' not in package and package['version'] != '1.0.0':
                errors.append(f'{crate}: stale local lock entry {package}')
        for path in sorted((root / crate).rglob('*.rs')):
            if 'target' in path.relative_to(root / crate).parts:
                continue
            relative = str(path.relative_to(root))
            files.append(relative)
            sites.extend(dict(path=relative, **site) for site in unsafe_sites(path.read_text()))
    main = (root / 'os/src/main.rs').read_text()
    if not re.search(r'println!\(\s*"[^"\n]*CCNUOS v\{\}[^"\n]*",\s*env!\("CARGO_PKG_VERSION"\)', main):
        errors.append('kernel banner must use CARGO_PKG_VERSION')
    return {'limitation': __doc__, 'versions': versions, 'version_errors': errors,
            'files': files, 'counts': dict(Counter(site['kind'] for site in sites)),
            'total': len(sites), 'missing': [s for s in sites if not s['documented']],
            'sites': sites}


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--root', type=Path, default=Path(__file__).resolve().parents[1])
    args = parser.parse_args()
    report = audit(args.root)
    print(json.dumps(report, ensure_ascii=False, indent=2))
    raise SystemExit(bool(report['missing'] or report['version_errors']))
