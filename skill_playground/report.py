# /// script
# requires-python = ">=3.11"
# dependencies = ["inspect-ai==0.3.292"]
# ///
"""Print a Markdown report from saved playground evaluations."""

import argparse
from collections import Counter
from dataclasses import dataclass
from pathlib import Path

from inspect_ai.log import EvalLog, read_eval_log, read_eval_log_samples
from inspect_ai.scorer import CORRECT, INCORRECT

LOG_DIR = Path(__file__).resolve().parent / "_runs" / "evals"


def successful_commands(messages):
    calls = {}
    for msg in messages:
        if msg.role == "assistant":
            for call in msg.tool_calls or []:
                if call.function == "command":
                    calls[call.id] = call.arguments.get("argv", [])
        elif msg.role == "tool" and msg.tool_call_id in calls and not msg.error:
            # Inspect wraps long successful results before showing them to the model.
            text = msg.text.split("<START_TOOL_OUTPUT>\n", 1)[-1] if msg.text.startswith("\nThe output of your call") else msg.text
            if text.startswith("exit 0\n"):
                yield calls[msg.tool_call_id]


def print_run(path: str | Path) -> None:
    log = read_eval_log(path, header_only=True)
    samples = read_eval_log_samples(path, all_samples_required=False, resolve_attachments=True,
                                    exclude_fields={"events"})
    meta = log.eval.metadata
    delivery = meta.get("skill_delivery", "none" if meta["skill"] == "without" else "file")
    limits = log.eval.config
    print(f"\n## {log.eval.created} · {log.eval.model}\n")
    output_limit = log.plan.config.max_tokens
    print(f"Skill `{meta['skill'][:12]}` · suite `{meta.get('suite', 'unrecorded')[:12]}` · "
          f"{limits.turn_limit} turn cap · {limits.token_limit:,} token threshold · {limits.time_limit}s per attempt · "
          f"{output_limit} output tokens per call · reasoning {log.plan.config.reasoning_effort or 'provider default'}\n")
    if meta.get("grading_suite"):
        print(f"Regraded from saved attempts with suite `{meta['grading_suite'][:12]}`.\n")
    print("| Task | Attempt | Result | Skill delivery | Turns | Tokens in / out | Seconds | Failed checks |")
    print("|---|---:|---|---|---:|---:|---:|---|")
    counts = Counter()
    total_tokens = 0
    order = {task: index for index, task in enumerate(meta["tasks"])}
    rows = []
    for s in samples:
        score = (s.scores or {}).get("grade")
        checks = (score.metadata or {}) if score else {}
        failures = checks.get("failed_checks", [])
        skill_access = delivery
        if delivery == "file":
            opened = any(command and command[0] in {"cat", "grep", "nl", "head", "tail"}
                         and "/tmp/SKILL.md" in command for command in successful_commands(s.messages))
            skill_access = "file opened" if opened else "file unopened"
        if s.error:
            result = "error"
        elif s.limit:
            result = f"limit ({s.limit.type})"
        elif score is None:
            result = "unscored"
        else:
            result = "pass" if score.value == CORRECT else "fail"
        counts[result] += 1
        usage = list(s.model_usage.values())
        total_tokens += sum(u.total_tokens for u in usage)
        inputs = sum(u.input_tokens + (u.input_tokens_cache_read or 0) + (u.input_tokens_cache_write or 0)
                     for u in usage)
        tokens = f"{inputs:,} / {sum(u.output_tokens for u in usage):,}" if usage else "—"
        detail = (s.error.message if s.error else ", ".join(failures)).splitlines()
        detail = detail[0].replace("|", "\\|") if detail else ""
        row = (f"| {s.id} | {s.epoch} | {result} | {skill_access} | "
               f"{s.turn_count or 0} | {tokens} | {s.total_time or 0:.1f} | {detail} |")
        rows.append((order[s.id], s.epoch, row))
    for _, _, row in sorted(rows):
        print(row)
    expected = len(meta["tasks"]) * (limits.epochs or 1)
    if len(rows) < expected:
        counts["missing"] = expected - len(rows)
    exceptions = [f"{n} {k}" for k, n in counts.items() if k != "pass"]
    summary = " · ".join([f"**{counts['pass']}/{expected} passed**", *exceptions, f"{total_tokens:,} tokens"])
    print(f"\n{summary}")
    print(f"\nTranscript `{Path(path).name}` · run {log.status}")
    if log.error:
        print(f"\n{log.error.message}")


@dataclass
class Condition:
    path: Path
    log: EvalLog
    passes: Counter
    tokens: int
    limited: int


def read_condition(path: Path) -> Condition:
    log = read_eval_log(path, header_only=True)
    meta = log.eval.metadata or {}
    if log.status != "success" or not meta.get("suite") or not meta.get("tasks"):
        raise ValueError(f"{path.name} needs a complete run with suite and task metadata")
    delivery = "none" if meta.get("skill") == "without" else "system prompt"
    if not meta.get("skill") or meta.get("skill_delivery") != delivery:
        raise ValueError(f"{path.name} has missing or incompatible skill delivery")
    epochs = log.eval.config.epochs or 1
    pending = {(task, epoch) for task in meta["tasks"] for epoch in range(1, epochs + 1)}
    condition = Condition(path, log, Counter(), 0, 0)
    for sample in read_eval_log_samples(path, exclude_fields={"events", "messages"}):
        key = sample.id, sample.epoch
        grade = (sample.scores or {}).get("grade")
        tokens = sum(u.total_tokens for u in sample.model_usage.values())
        if key not in pending or sample.error or not grade or grade.value not in (CORRECT, INCORRECT) or not tokens:
            raise ValueError(f"{path.name} has a duplicate, unexpected or invalid attempt {key}")
        pending.remove(key)
        condition.tokens += tokens
        if sample.limit:
            condition.limited += 1
        elif grade.value == CORRECT:
            condition.passes[sample.id] += 1
    if pending:
        raise ValueError(f"{path.name} is missing {len(pending)} attempts")
    return condition


def compare_pair(first: Condition, second: Condition) -> tuple[str, str]:
    control, skill = (first, second) if first.log.eval.metadata["skill"] == "without" else (second, first)
    a, b = control.log.eval, skill.log.eval
    meta = b.metadata
    if a.metadata["skill"] != "without" or meta["skill"] == "without":
        raise ValueError("Supply one run without the skill and one with the skill")
    for field in ("suite", "tasks", "grading_suite"):
        if a.metadata.get(field) != meta.get(field):
            raise ValueError(f"Different {field} in {control.path.name} and {skill.path.name}")
    generation = skill.log.plan.config
    if a.model != b.model or a.config != b.config or control.log.plan.config != generation:
        raise ValueError("Model, evaluation limits, parallelism and generation settings must match")

    limits = b.config
    epochs = limits.epochs or 1
    n = len(meta["tasks"]) * epochs
    before, after = control.passes.total(), skill.passes.total()
    effort = generation.reasoning_effort or "provider default"
    delta = 100 * (after - before) / n
    summary = (f"| {b.model} | {effort} | {before}/{n} | {after}/{n} | {delta:+.1f} | "
               f"{skill.tokens/control.tokens:.2f}× |")
    lines = [
        f"## {b.model} · reasoning {effort}", "",
        f"Suite `{meta['suite'][:12]}` · skill `{meta['skill'][:12]}` · {epochs} attempts per task per condition",
        f"· {limits.turn_limit} turns · {limits.token_limit:,} tokens · {generation.max_tokens:,} output per call "
        f"· {limits.time_limit}s · {limits.max_samples} parallel", "",
        "| Condition | Pass rate | Limited | Total tokens | Tokens per pass |",
        "|---|---:|---:|---:|---:|",
    ]
    for label, run in [("Without skill", control), ("With skill", skill)]:
        count = run.passes.total()
        cost = f"{run.tokens/count:,.0f}" if count else "—"
        lines.append(f"| {label} | {count/n:.1%} | {run.limited} | {run.tokens:,} | {cost} |")
    lines.extend(["", "| Task | Without | With | Δ passes |", "|---|---:|---:|---:|"])
    for task in meta["tasks"]:
        x, y = control.passes[task], skill.passes[task]
        lines.append(f"| {task} | {x}/{epochs} | {y}/{epochs} | {y-x:+d} |")
    lines.extend(["", f"Without skill `{control.path.name}`", "", f"With skill `{skill.path.name}`", ""])
    return summary, "\n".join(lines)


def comparison(paths: list[Path]) -> str:
    if not paths or len(paths) % 2:
        raise ValueError("Pass a pair of .eval files for each model")
    overview = [
        "# Covmap skill comparison", "",
        "Each row compares matched runs. Limited attempts count as failures. "
        "The token ratio includes cached input and divides usage with the skill by usage without it.", "",
        "| Model | Reasoning | Without | With | Δ percentage points | Token ratio |",
        "|---|---|---:|---:|---:|---:|",
    ]
    details = []
    for a, b in zip(paths[::2], paths[1::2]):
        summary, detail = compare_pair(read_condition(a), read_condition(b))
        overview.append(summary)
        details.append(detail)
    return "\n".join([*overview, "", *details])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compare", action="store_true", help="Compare explicit pairs of logs, one pair per model.")
    parser.add_argument("logs", nargs="*", type=Path, help="Specific .eval files. Default: all saved evaluation runs.")
    args = parser.parse_args()
    if args.compare:
        try:
            print(comparison(args.logs))
        except ValueError as error:
            parser.error(str(error))
    else:
        paths = args.logs or sorted(LOG_DIR.glob("*.eval"), reverse=True)
        if not paths:
            print("No playground evaluations recorded yet.")
        for path in paths:
            print_run(path)
