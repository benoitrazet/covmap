# /// script
# requires-python = ">=3.11"
# dependencies = ["inspect-ai==0.3.292"]
# ///
"""Exercise the comparison contract without Docker or saved logs."""

import sys
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace as Record
from unittest.mock import patch

import report
import run


class ComparisonTests(unittest.TestCase):
    def setUp(self):
        def header(skill, delivery):
            meta = dict(tasks=["T1", "T2"], skill=skill, skill_delivery=delivery, suite="suite")
            limits = Record(epochs=1, token_limit=100, time_limit=60, turn_limit=10, max_samples=2)
            return Record(status="success", eval=Record(metadata=meta, config=limits, model="test"),
                          plan=Record(config=Record(reasoning_effort="low", max_tokens=50)))

        def sample(task, limit=None):
            return Record(id=task, epoch=1, scores={"grade": Record(value=report.CORRECT)},
                          model_usage={"test": Record(total_tokens=100)}, limit=limit, error=None)

        self.a, self.b = Path("control.eval"), Path("skill.eval")
        self.control = header("without", "none")
        self.skill = header("digest", "system prompt")
        self.logs = {self.a: self.control, self.b: self.skill}
        self.samples = {self.a: [sample("T1", "turn"), sample("T2")],
                        self.b: [sample("T2"), sample("T1")]}

    def render(self):
        with patch.object(report, "read_eval_log", side_effect=lambda path, **kw: self.logs[path]), \
             patch.object(report, "read_eval_log_samples", side_effect=lambda path, **kw: self.samples[path]):
            return report.comparison([self.b, self.a])

    def test_pairs_by_task_and_counts_limits_as_failures(self):
        text = self.render()
        self.assertIn("| test | low | 1/2 | 2/2 | +50.0 | 1.00× |", text)
        self.assertIn("| T1 | 0/1 | 1/1 | +1 |", text)
        self.assertIn("| Without skill | 50.0% | 1 | 200 | 200 |", text)

    def test_runner_pairs_each_model(self):
        argv = ["run.py", "--compare", "--model", "one", "--model", "two", "T1", "T9"]
        with tempfile.TemporaryDirectory() as directory:
            paths = [Path(directory) / f"{i}.eval" for i in range(4)]
            with patch.object(sys, "argv", argv), patch.object(run, "run_condition", side_effect=paths) as evaluate, \
                 patch.object(run, "comparison", return_value="summary") as compare, patch("builtins.print"):
                run.main()
            calls = [(c.args[1], [p.parent.name.split("_")[0] for p in c.args[2]], c.args[3])
                     for c in evaluate.call_args_list]
            self.assertEqual(calls, [(model, ["T1", "T9"], skill) for model in ["one", "two"]
                                     for skill in [None, run.SKILL.read_text()]])
            compare.assert_called_once_with(paths)
            self.assertEqual(paths[0].with_suffix(".md").read_text(), "summary")

    def test_rejects_unmatched_settings(self):
        for target, field, value in [
            (self.skill.eval, "model", "other"),
            (self.skill.eval.config, "epochs", 2),
            (self.skill.eval.config, "token_limit", 200),
            (self.skill.plan.config, "reasoning_effort", "high"),
        ]:
            with self.subTest(field=field), patch.object(target, field, value):
                with self.assertRaises(ValueError):
                    self.render()
        for field, value in [("suite", "other"), ("skill_delivery", "file"), ("tasks", ["T1"]),
                             ("grading_suite", "other"), ("skill", "without")]:
            with self.subTest(field=field), patch.dict(self.skill.eval.metadata, {field: value}):
                with self.assertRaises(ValueError):
                    self.render()

    def test_rejects_invalid_attempts(self):
        sample = self.samples[self.b][0]
        for field, value in [("id", "T1"), ("error", "timeout"), ("scores", {}), ("model_usage", {})]:
            with self.subTest(field=field), patch.object(sample, field, value):
                with self.assertRaises(ValueError):
                    self.render()
        self.samples[self.b].pop()
        with self.assertRaises(ValueError):
            self.render()


if __name__ == "__main__":
    unittest.main()
