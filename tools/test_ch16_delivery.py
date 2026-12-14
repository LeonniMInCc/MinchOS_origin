import importlib.util
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]

class DeliveryTests(unittest.TestCase):
    def api(self):
        path = ROOT / "tools/grade-ch16.py"
        self.assertTrue(path.exists(), "chapter 16 needs a verified original-grader entry point")
        spec = importlib.util.spec_from_file_location("grade_ch16", path)
        assert spec is not None and spec.loader is not None
        module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
        return module

    def test_zero_point_gate_cannot_hide_behind_full_score(self):
        api = self.api()
        report = {"pass": False, "failed_checks": 1, "total": 30, "earned": 30,
                  "chapters": [{"chapter": 16, "points": 30, "earned": 30,
                     "checks": [{"points": 0, "earned": 0, "fails": ["stub"]}]}]}
        with self.assertRaisesRegex(AssertionError, "failed"):
            api.validate_grade(report, [16])

    def good(self):
        return {"pass": True, "failed_checks": 0, "total": 30, "earned": 30,
                "chapters": [{"chapter": 16, "points": 30, "earned": 30,
                    "checks": [{"points": 30, "earned": 30, "fails": []},
                               {"points": 0, "earned": 0, "fails": []}]}]}

    def test_missing_chapter_is_not_a_complete_regression(self):
        with self.assertRaisesRegex(AssertionError, "chapters"):
            self.api().validate_grade(self.good(), list(range(1, 17)))

    def test_full_score_with_hidden_failure_is_rejected(self):
        report = self.good()
        report["chapters"][0]["checks"][1]["fails"] = ["gate"]
        with self.assertRaisesRegex(AssertionError, "failed"):
            self.api().validate_grade(report, [16])

    def test_inconsistent_totals_are_rejected(self):
        report = self.good()
        report["total"] = 99
        with self.assertRaisesRegex(AssertionError, "total"):
            self.api().validate_grade(report, [16])

    def test_complete_report_is_accepted(self):
        self.api().validate_grade(self.good(), [16])

if __name__ == "__main__":
    unittest.main()
