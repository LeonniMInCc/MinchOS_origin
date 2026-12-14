import importlib.util
import pathlib
import unittest

class RuntimeTests(unittest.TestCase):
    def test_strict_checks_reject_false_success(self):
        path = pathlib.Path(__file__).with_name("ch16_runtime.py")
        self.assertTrue(path.exists(), "safe ch16 runtime helper missing")
        spec = importlib.util.spec_from_file_location("runtime", path)
        assert spec is not None and spec.loader is not None
        module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
        module.check("bytes=4 eof=0", must=["bytes=4", "eof=0"], must_not=["CORRUPT"])
        for log in ["bytes=4", "bytes=4 eof=0 CORRUPT"]:
            with self.assertRaises(AssertionError):
                module.check(log, must=["bytes=4", "eof=0"], must_not=["CORRUPT"])

if __name__ == "__main__":
    unittest.main()
