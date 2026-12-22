# /// script
# requires-python = ">=3.11"
# dependencies = ["inspect-ai==0.3.292"]
# ///
"""Exercise the comparison contract without Docker or saved logs."""

import csv
import os
import sys
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace as Record
from unittest.mock import patch

import bedrock_check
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
            return Record(id=task, epoch=1, total_time=1.5, scores={"grade": Record(value=report.CORRECT)},
                          model_usage={"test": Record(total_tokens=100)}, limit=limit, error=None)

        self.a, self.b = Path("control.eval"), Path("skill.eval")
        self.control = header("without", "none")
        self.skill = header("digest", "system prompt")
        self.logs = {self.a: self.control, self.b: self.skill}
        self.samples = {self.a: [sample("T1", "turn"), sample("T2")],
                        self.b: [sample("T2"), sample("T1")]}

    def render(self, paths=None):
        with patch.object(report, "read_eval_log", side_effect=lambda path, **kw: self.logs[path]), \
             patch.object(report, "read_eval_log_samples", side_effect=lambda path, **kw: self.samples[path]):
            return report.comparison(paths if paths is not None else [self.b, self.a])

    def three_conditions(self):
        tutorial = Path("tutorial.eval")
        paths = [self.a, tutorial, self.b]
        self.logs[tutorial] = Record(status="success", eval=Record(**vars(self.skill.eval)), plan=self.skill.plan)
        self.samples[tutorial] = [Record(**vars(sample)) for sample in self.samples[self.b]]
        for sample in self.samples[tutorial]:
            sample.limit = "token"
        for path, name in zip(paths, ("bare", "tutorial", "skill")):
            self.logs[path].stats = Record(started_at="2026-12-15T00:00:00Z", completed_at="2026-12-15T00:00:07Z")
            self.logs[path].eval.metadata = dict(
                condition=name, delivery="none" if name == "bare" else "system prompt",
                documents={"tutorial": "a" * 64, "skill": "b" * 64}, tasks=["T1", "T2"], suite="suite")
        return paths

    def test_three_conditions_in_any_order(self):
        paths = self.three_conditions()
        text = self.render(paths[::-1])
        self.assertIn("| test | low | 1/2 | 0/2 | 2/2 | -50.0 | +50.0 | +100.0 |", text)
        self.assertIn("| T1 | 0/1 | 0/1 | 1/1 |", text)
        self.assertIn("| Tutorial | 0.0% | 2 | 7.0 | 200 | — |", text)
        self.assertIn("| Bare | 50.0% | 1 | 7.0 | 200 | 200 |", text)

    def test_import_baseline_once(self):
        paths = self.three_conditions()
        with tempfile.TemporaryDirectory() as directory, \
                patch.object(report, "RESULTS", Path(directory) / "results.csv"), \
                patch.object(report, "read_eval_log", side_effect=lambda p, **kw: self.logs[p]), \
                patch.object(report, "read_eval_log_samples", side_effect=lambda p, **kw: self.samples[p]):
            report.RESULTS.write_text(Path(__file__).with_name("results.csv").read_text().splitlines()[0] + "\n")
            with self.assertRaisesRegex(ValueError, "baseline"):
                report.add_model(paths, "Test", None)
            tasks = [p.parent.name for p in run.BASELINE]
            for path in paths:
                log = self.logs[path]
                log.eval.task_id = path.stem
                log.eval.metadata["tasks"] = tasks
                log.eval.config = Record(epochs=5, turn_limit=24, token_limit=300_000, time_limit=120)
                log.plan.config.max_tokens = 1200
                sample = self.samples[path][0]
                self.samples[path] = [Record(**{**vars(sample), "id": task, "epoch": i})
                                      for task in tasks for i in range(1, 6)]
            report.add_model(paths[::-1], "Test", None)
            with self.assertRaisesRegex(ValueError, "already"):
                report.add_model(paths, "Alias", 32)
            with report.RESULTS.open() as file:
                rows = list(csv.DictReader(file))
            self.assertEqual([r["condition"] for r in rows], list(report.CONDITIONS))
            self.assertEqual([r["passes"] for r in rows], ["0", "0", "70"])
            self.assertEqual(rows[0]["tokens"], "7000")
            self.assertEqual(rows[0]["parameters_b"], "")

    def test_rejects_incomplete_or_inconsistent_comparisons(self):
        paths = self.three_conditions()
        for invalid in [paths[::2], paths * 2, paths[:1], []]:
            with self.subTest(paths=invalid), self.assertRaises(ValueError):
                self.render(invalid)
        for field, value in [("condition", "both"), ("delivery", "none"), ("suite", "other"),
                             ("documents", {"tutorial": "c" * 64, "skill": "b" * 64})]:
            with self.subTest(field=field), patch.dict(self.logs[paths[1]].eval.metadata, {field: value}), \
                    self.assertRaises(ValueError):
                self.render(paths)

    def test_document_delivery_on_every_turn(self):
        documents = {name: file.read_text() for name, file in run.DOCUMENTS.items()}
        for name in ("bare", "tutorial", "skill"):
            prompt = run.instructions(name, documents)
            for label, document in documents.items():
                self.assertEqual(document in prompt, label == name)
            call = Record(input=[Record(role="system", text=prompt)])
            run.verify_delivery(name, documents, [call, call])
            for bad in ["".join(documents.values()), "truncated" if name != "bare" else documents["skill"]]:
                with self.assertRaises(RuntimeError):
                    run.verify_delivery(name, documents, [call, Record(input=[Record(role="system", text=bad)])])

    def test_pairs_by_task_and_counts_limits_as_failures(self):
        text = self.render()
        self.assertIn("| test | low | 1/2 | 2/2 | +50.0 | 1.00× |", text)
        self.assertIn("| T1 | 0/1 | 1/1 | +1 |", text)
        self.assertIn("| Without skill | 50.0% | 1 | 200 | 200 |", text)

    def test_mantle_tool_schema_and_route(self):
        for model, route, strict in [
            ("google.gemma-4-e2b", "openai/v1", False),
            ("google.gemma-4-26b-a4b", "openai/v1", False),
            ("qwen.qwen3-coder-next", "v1", True),
            ("nvidia.nemotron-nano-3-30b", "v1", True),
            ("openai.gpt-oss-20b", "v1", True),
        ]:
            with self.subTest(model=model), patch.object(bedrock_check, "get_model") as provider, \
                    patch.dict(os.environ, AWS_REGION="us-east-1", AWS_BEARER_TOKEN_BEDROCK="test"):
                bedrock_check.playground_model(f"openai-api/bedrock/{model}")
                options = provider.call_args.kwargs
                self.assertEqual(options["base_url"], f"https://bedrock-mantle.us-east-1.api.aws/{route}")
                self.assertEqual(options["strict_tools"], strict)

    def test_runner_compares_recent_models_and_extra_model(self):
        argv = ["run.py", "--compare", "--recent-models", "--model", "extra", "T1", "T9"]
        models = [*run.RECENT_MODELS, "extra"]
        with tempfile.TemporaryDirectory() as directory:
            paths = [Path(directory) / f"{i}.eval" for i in range(3 * len(models))]
            with patch.object(sys, "argv", argv), patch.object(run, "run_condition", side_effect=paths) as evaluate, \
                 patch.object(run, "comparison", return_value="summary") as compare, patch("builtins.print"):
                run.main()
            calls = [(c.args[1], [p.parent.name.split("_")[0] for p in c.args[2]], c.args[3])
                     for c in evaluate.call_args_list]
            self.assertEqual(calls, [(model, ["T1", "T9"], condition) for model in models
                                     for condition in ("bare", "tutorial", "skill")])
            compare.assert_called_once_with(paths)
            self.assertEqual(paths[0].with_suffix(".md").read_text(), "summary")

    def test_single_condition_selection(self):
        for options, expected in [([], "skill"), (["--without-skill"], "bare"),
                                  (["--condition", "tutorial"], "tutorial"), (["--condition", "bare"], "bare")]:
            with self.subTest(options=options), patch.object(sys, "argv", ["run.py", *options]), \
                    patch.object(run, "run_condition") as evaluate:
                run.main()
                self.assertEqual(evaluate.call_count, 1)
                self.assertEqual(evaluate.call_args.args[3], expected)

    def test_challenges_require_explicit_selection(self):
        for requested, expected in [([], [f"T{i}" for i in range(1, 15)]),
                                    (["C1", "C2", "C3"], ["C1", "C2", "C3"])]:
            with self.subTest(requested=requested), patch.object(sys, "argv", ["run.py", *requested]), \
                    patch.object(run, "run_condition") as evaluate:
                run.main()
                selected = evaluate.call_args.args[2]
                self.assertEqual([p.parent.name.split("_")[0] for p in selected], expected)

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
