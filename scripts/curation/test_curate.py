"""Synthetic tests. No user state, network or model downloads."""
import datetime as dt
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

import curate


def item(name, text):
    return dict(memory_id=name, version=1, body=text, source_id=name + "-source")


class CurationTests(unittest.TestCase):
    day = dt.date(2026, 12, 31)

    def test_date_is_inclusive_and_age_is_not_expiry(self):
        self.assertEqual(curate.stale("有效期至：2026-12-30", self.day), ["past-validity-date"])
        for text in ["expires: 2026-12-31", "expires: 2026-02-31", "2025-01-01",
                     "never deprecated", "updated: 2024-01-01"]:
            self.assertEqual(curate.stale(text, self.day), [])
        self.assertEqual(curate.stale("Status: superseded", self.day), ["marked-obsolete"])

    def test_lexical_mode_extracts_quotes_and_warns_on_number_changes(self):
        a = "生产环境项目 orchard 发布端口统一使用 8080。"
        b = a.replace("8080", "9090")
        items = [item("a", a), item("b", b), item("c", a), item("d", "   ")]
        report = curate.analyze(items, self.day, None, 0.5)
        self.assertEqual(report["mode"], "lexical")
        self.assertEqual(report["items"][0]["summary"], a)
        self.assertNotIn("body", report["items"][0])
        self.assertEqual(report["items"][-1]["summary"], "")
        self.assertEqual(len(report["pairs"]), 3)
        self.assertEqual(sorted(p["kind"] for p in report["pairs"]),
                         ["exact", "lexical", "lexical"])
        self.assertEqual(sum(p["check_numbers"] for p in report["pairs"]), 2)
        self.assertEqual(report["pairs"][0]["left"]["version"], 1)

    def test_central_excerpt_is_from_source_and_inputs_are_bounded(self):
        source = "Orange orchard. Harvest the orange orchard. Upload the build."
        out = curate.analyze([item("a", source)], self.day, None, 0.8)
        self.assertIn(out["items"][0]["summary"], source)
        self.assertIn("orchard", out["items"][0]["summary"])
        with self.assertRaises(ValueError):
            curate.analyze([item("x", "line\n" * 3000)], self.day, None, 0.8)
        with self.assertRaises(ValueError):
            curate.analyze([item("x", "hello")], self.day, None, float("nan"))

    def test_near_opposites_are_routed_to_conflict_review(self):
        a = "Production changes must run the full test suite before deployment."
        b = a.replace("must run", "must not run")
        report = curate.analyze([item("a", a), item("b", b)], self.day, None, 0.7)
        self.assertEqual(report["pairs"][0]["next"], "review-conflict")
        self.assertTrue(report["pairs"][0]["check_negation"])

    def test_context_fails_closed(self):
        expected = [{"memory_id": "a", "version": 1}]
        clean = dict(schema_version=1, items=[item("a", "secret")],
                     warnings=[], truncated=False)
        self.assertEqual(curate.checked(clean, expected)[0]["body"], "secret")
        for patch in [dict(truncated=True), dict(warnings=[{}]), dict(items=[]),
                      dict(items=[item("b", "secret")]),
                      dict(items=[dict(clean["items"][0], version=2)]),
                      dict(items=[dict(clean["items"][0], capture_warnings=["capture-dirty"])])]:
            with self.assertRaises(ValueError):
                curate.checked({**clean, **patch}, expected)

    def test_refuse_missing_or_unverified_model(self):
        with tempfile.TemporaryDirectory() as tmp:
            with self.assertRaises((ValueError, OSError)):
                curate.load_model(Path(tmp))

    @unittest.skipUnless(os.getenv("CHM_TEST_MODEL"), "optional local MiniLM")
    def test_real_multilingual_model(self):
        model = curate.load_model(Path(os.environ["CHM_TEST_MODEL"]))
        data = [item("a", "发布前必须运行所有测试。"),
                item("b", "All tests must be run before deployment."),
                item("c", "Water the garden every morning.")]
        report = curate.analyze(data, self.day, model, curate.SEMANTIC_THRESHOLD)
        self.assertEqual(report["mode"], "semantic")
        self.assertEqual(len(report["pairs"]), 1, report["pairs"])
        self.assertEqual(report["pairs"][0]["kind"], "semantic")

    @unittest.skipUnless(os.getenv("CHM_TEST_BIN"), "set CHM_TEST_BIN to test CLI boundary")
    def test_actual_project_and_version_guard(self):
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp).resolve()
            chm = [str(Path(os.environ["CHM_TEST_BIN"]).resolve()),
                   "--state-dir", str(base / "state"), "--json", "memory"]
            for project in ["demo", "other"]:
                path = base / project
                path.mkdir()
                (path / "a.md").write_text("保留中文。\nexpires: 2000-01-01" if project == "demo"
                                            else "foreign_marker", encoding="utf-8")
                subprocess.check_output(chm + ["root", "add", "--project", project,
                                       "--harness", "dsh", "--path", str(path)])
            subprocess.check_output(chm + ["scan"])
            cmd = [sys.executable, str(Path(curate.__file__).resolve()), "--chm", chm[0],
                   "--state-dir", chm[2], "--project", "demo"]
            result = subprocess.check_output(cmd + ["--all"])
            self.assertNotIn(b"foreign_marker", result)
            data = json.loads(result)["items"]
            self.assertEqual(len(data), 1)
            self.assertEqual(data[0]["stale_reasons"], ["past-validity-date"])
            self.assertEqual(data[0]["importance"], 20)
            selected = cmd + ["--item", data[0]["memory_id"] + "@1"]
            self.assertEqual(json.loads(subprocess.check_output(selected))["items"], data)
            (base / "demo/a.md").write_text("second_revision_marker", encoding="utf-8")
            subprocess.check_output(chm + ["scan"])
            failed = subprocess.run(selected, capture_output=True)
            self.assertNotEqual(failed.returncode, 0)
            self.assertFalse(failed.stdout)
            self.assertNotIn(b"second_revision_marker", failed.stderr)


if __name__ == "__main__":
    unittest.main()
