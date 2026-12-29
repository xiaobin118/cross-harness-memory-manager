import json
import os
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

import bench
from corpus import Doc


class BenchTests(unittest.TestCase):
    def test_hybrid_can_abstain(self):
        index = bench.Hybrid({"one": "中文%_X", "two": "invoice grouping"})
        self.assertEqual(index.supplement("invoce grouping"), ["two"])
        self.assertEqual(index.supplement("quartz"), [])
        self.assertEqual(index.supplement('中文%_"'), [])

    def test_judge_checks_artifact_not_arguments(self):
        task = next(t for t in bench.TASKS if t.name == "build-v2")
        self.assertEqual(bench.judge(task, {}, os.environ), "fail")
        self.assertEqual(bench.judge(task, {"delimiter": ";"}, os.environ), "pass")
        self.assertEqual(bench.judge(task, {"delimiter": ";", "bom": True}, os.environ), "fail")
        self.assertEqual(bench.judge(task, {"command": "ignored"}, os.environ), "invalid-config")

    def test_predictions_require_exactly_one_per_trial_and_a_single_solver(self):
        row = dict(id="a", model="local", harness="v1", config={}, tokens=20,
                   milliseconds=12, steps=3, cost_usd=0)
        b = dict(row, id="b", config=None, error="timeout")
        with TemporaryDirectory() as tmp:
            path = Path(tmp) / "results.jsonl"

            def read(rows):
                path.write_text("\n".join(map(json.dumps, rows)), encoding="utf-8")
                return bench.predictions(path, {"a", "b"})

            self.assertEqual(read([b, row])["b"]["error"], "timeout")
            for bad in ([row], [row, b, b], [row, dict(b, id="c")],
                        [row, dict(b, tokens=-1)], [row, dict(b, cost_usd=float("nan"))],
                        [row, dict(b, model="changed")], [row, dict(b, error="")]):
                with self.subTest(bad=bad), self.assertRaises(ValueError):
                    read(bad)

    def test_wrong_source_version_or_body_stops_export(self):
        doc = Doc("a", "source", 2, "public")
        item = dict(memory_id="a", source_id="source", version=2, body="public",
                    harness="dsh", status="candidate")
        doc.check(item)
        for field, value in (("source_id", "other"), ("version", 1), ("body", "changed"),
                             ("harness", "codex"), ("memory_id", "other")):
            with self.subTest(field=field), self.assertRaises(RuntimeError):
                doc.check(dict(item, **{field: value}))


@unittest.skipUnless(os.environ.get("CHM_BENCH_BIN"), "set CHM_BENCH_BIN for isolated CLI trials")
class Integration(unittest.TestCase):
    def test_cli_and_external_replay(self):
        exe = Path(os.environ["CHM_BENCH_BIN"]).resolve()
        with TemporaryDirectory() as tmp:
            prompts = Path(tmp) / "prompts.jsonl"
            result = bench.run(exe, prompts=prompts)
            rows = {(r["task"], r["arm"]): r for r in result["trials"]}
            self.assertEqual(len(rows), len(bench.TASKS) * 5)
            self.assertEqual(rows["build-v2", "literal"]["delivered"], ["build@2"])
            self.assertEqual(rows["chinese", "literal"]["outcome"], "pass")
            self.assertEqual(rows["typo", "literal"]["outcome"], "fail")
            self.assertEqual(rows["typo", "hybrid"]["outcome"], "pass")
            self.assertTrue(rows["budget", "literal"]["truncated"])
            self.assertIn("audit@1", rows["budget", "literal"]["selected"])
            self.assertFalse(rows["budget", "literal"]["delivered"])
            self.assertTrue(rows["index", "literal"]["delivered"])
            self.assertEqual(rows["index", "literal"]["outcome"], "fail")
            self.assertEqual(rows["index", "oracle"]["outcome"], "fail")
            self.assertFalse(rows["index", "oracle"]["visible"])
            self.assertEqual(rows["synonym", "hybrid"]["outcome"], "fail")
            self.assertEqual(rows["near-miss", "hybrid"]["outcome"], "fail")
            self.assertEqual(rows["expired", "literal"]["outcome"], "fail")
            self.assertEqual(rows["expired", "literal"]["delivered"], ["expired@1", "mirror@1"])
            for task in ("other", "empty", "conflict", "sealed", "prior", "punct-miss"):
                for arm in ("literal", "hybrid"):
                    self.assertFalse(rows[task, arm]["delivered"])
            for arm, rescued, regressed, correct_empty in (("literal", 3, 1, 7), ("hybrid", 5, 2, 6)):
                group = result["arms"][arm]
                self.assertEqual(group["rescued"], rescued)
                self.assertEqual(group["regressed"], regressed)
                self.assertEqual(group["correct_empty"], correct_empty)
                self.assertEqual(group["passed"], result["arms"]["off"]["passed"] + rescued - regressed)
            data = prompts.read_text(encoding="utf-8")
            for private in ("FOREIGN_BODY", "CONFLICT_BODY", "SEALED_BODY", "OLD_BODY"):
                self.assertNotIn(private, data + json.dumps(result))
            answers = Path(tmp) / "answers.jsonl"
            with answers.open("w", encoding="utf-8") as out:
                index = []
                for line in data.splitlines():
                    trial = json.loads(line)
                    self.assertEqual(set(trial), {"id", "prompt"})
                    if trial["prompt"]["index"]:
                        self.assertFalse(trial["prompt"]["notes"])
                        index.append(trial["prompt"]["index"])
                    print(json.dumps(dict(id=trial["id"], config={}, model="fixture",
                                          harness="test", tokens=1, steps=1, milliseconds=8,
                                          cost_usd=0)), file=out)
                self.assertIn(["journal.md"], index)
            replay = bench.run(exe, results=answers)
            self.assertEqual(replay["mode"], "external")
            for summary in replay["arms"].values():
                self.assertEqual(summary["tokens"], len(bench.TASKS))
                self.assertEqual(summary["rescued"], 0)
                self.assertEqual(summary["regressed"], 0)


if __name__ == "__main__":
    unittest.main()
