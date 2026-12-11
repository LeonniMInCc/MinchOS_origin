"""Parser regressions. Synthetic protocol fixtures only; never demo data."""
import unittest
from trace_model import parse, virtual_address, fold_gaps

class TraceTest(unittest.TestCase):
    def test_midline_reuse_exec_and_idle(self):
        log = """@EV begin t=0 seq=1 detail=1
@EV new t=1 seq=2 pid=0 ppid=-1
@EV new t=2 seq=3 pid=1 ppid=0
@EV sched t=3 seq=4 pid=1
prompt> @EV sys t=4 seq=5 pid=1 id=63 phase=enter
@EV block t=5 seq=6 pid=1 reason=io
@EV idle t=6 seq=7 reason=io
@EV wake t=100 seq=8 pid=1
@EV sched t=101 seq=9 pid=1
@EV sys t=102 seq=10 pid=1 id=63 phase=return span=5 ret=1
@EV layout t=103 seq=11 pid=1 phase=begin reason=exec
@EV area t=104 seq=12 pid=1 snapshot=11 vpn=0x7fffffe pages=1 ppn=0x900 perm=RW-- role=trapcontext
@EV layout t=105 seq=13 pid=1 snapshot=11 phase=end
@EV layout t=106 seq=14 pid=1 phase=begin reason=exec
@EV area t=107 seq=15 pid=1 snapshot=14 vpn=0x10 pages=2 ppn=0x901 perm=R-XU role=load
@EV layout t=108 seq=16 pid=1 snapshot=14 phase=end
@EV exit t=110 seq=17 pid=1 code=0
@EV new t=111 seq=18 pid=1 ppid=0
@EV sched t=112 seq=19 pid=1
@EV exit t=113 seq=20 pid=1 code=0
@EV exit t=114 seq=21 pid=0 code=0
@EV end t=115 seq=22 status=ok
"""
        m = parse(log)
        self.assertEqual(len(m["processes"]), 3)
        old, new = m["processes"][1:]
        self.assertNotEqual(old["uid"], new["uid"])
        self.assertEqual(new["parent"], m["processes"][0]["uid"])
        self.assertEqual([(s["start"],s["end"]) for s in old["runs"]], [(3,5),(101,110)])
        self.assertEqual(len(old["layouts"]), 2)
        call = m["calls"][0]
        self.assertEqual(call["wall_us"],98)
        self.assertEqual(call["scheduled_us"],2)
        self.assertEqual(call["offcpu_us"],96)
        self.assertEqual(m["idle"], [[6,101]])
        self.assertFalse(m["warnings"])
    def test_sv39(self):
        self.assertEqual(virtual_address(0x7fffffe), "0xffffffffffffe000")
    def test_missing_and_broken_stream(self):
        for log in ["nothing", "@EV sched t=1 seq=2 pid=4\n",
                    "@EV begin t=2 seq=1\n@EV end t=1 seq=2 status=ok\n"]:
            self.assertRaises(ValueError, parse, log)
    def test_truncated(self):
        m=parse("@EV begin t=0 seq=1\n@EV new t=1 seq=2 pid=0 ppid=-1\n@EV sched t=2 seq=3 pid=0\n")
        self.assertTrue(m["warnings"])
        self.assertFalse(m["complete"])
        self.assertEqual(m["processes"][0]["runs"], [])
    def test_completed_call_in_open_run(self):
        prefix = "@EV begin t=0 seq=1 detail=1\n@EV new t=1 seq=2 pid=0 ppid=-1\n@EV sched t=2 seq=3 pid=0\n@EV sys t=3 seq=4 pid=0 id=63 phase=enter\n"
        cases = [
            ("@EV sys t=13 seq=5 pid=0 id=63 phase=return span=4 ret=1\n", 13 - 3, []),
            ("@EV block t=4 seq=5 pid=0 reason=io\n@EV idle t=5 seq=6 reason=io\n@EV wake t=10 seq=7 pid=0\n@EV sched t=11 seq=8 pid=0\n@EV sys t=13 seq=9 pid=0 id=63 phase=return span=4 ret=1\n", (4 - 3) + (13 - 11), [(2, 4)]),
        ]
        for suffix, busy, closed in cases:
            with self.subTest(suffix=suffix):
                m = parse(prefix + suffix)
                self.assertFalse(m["complete"])
                self.assertTrue(m["warnings"])
                # Observed prefixes help completed calls without inventing a deschedule.
                self.assertEqual([(r["start"], r["end"]) for r in m["processes"][0]["runs"]], closed)
                self.assertEqual(m["stats"]["scheduled_us"], sum(b - a for a, b in closed))
                call = m["calls"][0]
                self.assertEqual(call["wall_us"], 13 - 3)
                self.assertEqual(call["scheduled_us"], busy)
                self.assertEqual(call["offcpu_us"], call["wall_us"] - busy)

    def test_folds_only_idle(self):
        self.assertEqual(fold_gaps([[5,25000],[26000,28000]],15000),[[5,25000]])
        self.assertEqual(fold_gaps([[5,25000],[26000,28000]],1000),[[5,25000],[26000,28000]])
    def test_zero_threshold_disables_folding(self):
        self.assertEqual(fold_gaps([[5,25000],[26000,28000]],0),[])

    def test_unfinished_layout(self):
        m=parse("@EV begin t=0 seq=1\n@EV new t=1 seq=2 pid=0 ppid=-1\n@EV layout t=2 seq=3 pid=0 phase=begin reason=exec\n")
        self.assertTrue(m["warnings"])
    def test_html_name_is_data(self):
        m=parse("@EV begin t=0 seq=1\n@EV new t=1 seq=2 pid=0 ppid=-1\n@EV exec t=2 seq=3 pid=0 name=3c7363726970743e\n@EV end t=3 seq=4 status=ok\n")
        self.assertEqual(m["processes"][0]["name"],"<script>")

    def test_deadlock_has_pending_calls_but_complete_capture(self):
        m=parse("@EV begin t=0 seq=1 detail=1\n@EV new t=1 seq=2 pid=0 ppid=-1\n@EV sched t=2 seq=3 pid=0\n@EV sys t=3 seq=4 pid=0 id=63 phase=enter\n@EV block t=4 seq=5 pid=0 reason=io\n@EV end t=5 seq=6 status=deadlock\n")
        self.assertTrue(m["complete"])
        self.assertEqual(m["status"],"deadlock")
        self.assertIsNone(m["calls"][0]["end"])
        self.assertTrue(m["warnings"])

    def test_byte_and_sequence_corruption_rejected(self):
        for log in [
            "@EV begin t=0 seq=1\n@EV end t=1 seq=3 status=ok\n",
            "@EV begin t=0 seq=1\n@EV end t=1 seq=2 status=ok through_seq=0\n",
            "@EV begin t=0 seq=1\n@EV end t=1 seq=2 status=ok bytes=999\n",
            "@EV begin t=0 seq=1\n@EV frame t=1 seq=2 op=free ppn=0x1 used=0 total=1\n",
        ]:
            with self.subTest(log=log):
                self.assertRaises(ValueError,parse,log)

    def test_detail_off_does_not_invent_call_durations(self):
        m=parse("@EV begin t=0 seq=1 detail=0\n@EV new t=1 seq=2 pid=0 ppid=-1\n@EV sched t=2 seq=3 pid=0\n@EV sys t=3 seq=4 pid=0 id=172 phase=enter\n@EV exit t=4 seq=5 pid=0 code=0\n@EV end t=5 seq=6 status=ok\n")
        self.assertNotIn("wall_us",m["calls"][0])

    def test_renderer_escapes_script_terminator(self):
        from trace2html import render
        import json,re
        m=parse("@EV begin t=0 seq=1\n@EV end t=1 seq=2 status=ok\n")
        source='</script><script>alert("injected")</script>'
        html=render(m,source)
        match=re.search(r'<script id="trace-data" type="application/json">(.*?)</script>',html,re.S)
        assert match is not None
        payload=match.group(1)
        self.assertNotIn("<",payload)
        self.assertEqual(json.loads(payload)["source"],source)

    def test_browser_capture_rejects_stale_report(self):
        import hashlib
        import importlib.util
        from pathlib import Path
        from trace2html import render
        spec = importlib.util.spec_from_file_location("check_ch15", Path(__file__).with_name("check-ch15.py"))
        assert spec is not None and spec.loader is not None
        audit = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(audit)
        self.assertTrue(hasattr(audit, "same_capture"), "browser evidence must be bound to the exact report")
        model = parse("@EV begin t=0 seq=1\n@EV end t=1 seq=2 status=ok\n")
        html = render(model, "trace.log")
        browser = {"report_sha256": hashlib.sha256(html.encode()).hexdigest(),
                   "desktop": {"events": 2, "processes": 0},
                   "export": {"events": 2, "processes": 0, "complete": True, "status": "ok"}}
        audit.same_capture(browser, model, html)
        # Equal event totals do not make a different capture the same report.
        other = parse("@EV begin t=0 seq=1\n@EV end t=2 seq=2 status=ok\n")
        with self.assertRaisesRegex(AssertionError, "report changed"):
            audit.same_capture(browser, other, render(other, "trace.log"))
        browser["desktop"]["events"] = 1
        with self.assertRaises(AssertionError):
            audit.same_capture(browser, model, html)

    def test_partial_last_record_is_warned_and_never_counted(self):
        m=parse("@EV begin t=0 seq=1\n@EV new t=1 seq=2 pid=0 ppid=-1\n@EV sys t=2 seq=3 pid=0 id=")
        self.assertFalse(m["complete"])
        self.assertEqual(m["stats"]["events"],2)
        self.assertTrue(m["warnings"])

if __name__ == "__main__": unittest.main()

