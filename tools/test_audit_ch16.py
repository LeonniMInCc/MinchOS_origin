"""Chapter 16 release contract regressions (run from any directory)."""
from pathlib import Path
import tomllib
import unittest

ROOT = Path(__file__).resolve().parents[1]
CRATES = ("os", "user", "easy-fs", "easy-fs-fuse")

class VersionTests(unittest.TestCase):
    def test_release_versions_and_lockfiles(self):
        for crate in CRATES:
            with self.subTest(crate=crate):
                manifest = tomllib.loads((ROOT / crate / "Cargo.toml").read_text())
                self.assertEqual(manifest["package"]["version"], "1.0.0")
                packages = tomllib.loads((ROOT / crate / "Cargo.lock").read_text())["package"]
                for package in packages:
                    if "source" not in package:
                        self.assertEqual(package["version"], "1.0.0")

    def test_banner_uses_cargo_version(self):
        source = (ROOT / "os/src/main.rs").read_text()
        self.assertRegex(source, r'println!\(\s*"[^"\n]*CCNUOS v\{\}[^"\n]*",\s*env!\("CARGO_PKG_VERSION"\)')


class AuditTests(unittest.TestCase):
    def test_unsafe_inventory_ignores_comments_and_literals(self):
        import runpy
        audit = runpy.run_path(str(ROOT / "tools/audit-ch16.py"))
        source = '\n'.join([
            '// unsafe { }', '/* outer /* unsafe fn f() {} */ unsafe impl X {} */',
            'let text = r##"unsafe { }"##;', 'let text = "unsafe fn x() {}";',
            '// SAFETY: the unique lock guard owns the cell.', 'unsafe { x(); }',
            'unsafe fn missing() {}', '// SAFETY: serialized by the lock.',
            'unsafe impl Sync for X {}',
        ])
        found = audit['unsafe_sites'](source)
        self.assertEqual([(s['kind'], s['documented']) for s in found],
                         [('block', True), ('fn', False), ('impl', True)])

if __name__ == "__main__":
    unittest.main()
