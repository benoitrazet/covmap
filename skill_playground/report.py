# /// script
# requires-python = ">=3.11"
# dependencies = ["inspect-ai==0.3.292"]
# ///
"""Print a Markdown report from saved playground evaluations."""

import argparse
import csv
import math
import re
from collections import Counter
from dataclasses import dataclass
from datetime import datetime
from pathlib import Path

from inspect_ai.log import EvalLog, read_eval_log, read_eval_log_samples
from inspect_ai.scorer import CORRECT, INCORRECT

HERE = Path(__file__).resolve().parent
LOG_DIR = HERE / "_runs" / "evals"
RESULTS = HERE / "results.csv"
BASELINE = sorted(HERE.glob("T[0-9]*_*/PROMPT.md"), key=lambda p: int(p.parent.name[1:].split("_")[0]))
CONDITIONS = ("bare", "tutorial", "skill")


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
    if "condition" in meta:
        name = meta["condition"]
        delivery = meta["delivery"]
        reference = f"{name.title()} `{meta['documents'].get(name, 'none')[:12]}`"
    else:
        delivery = meta.get("skill_delivery", "none" if meta["skill"] == "without" else "file")
        reference = f"Skill `{meta['skill'][:12]}`"
    limits = log.eval.config
    print(f"\n## {log.eval.created} · {log.eval.model}\n")
    output_limit = log.plan.config.max_tokens
    print(f"{reference} · suite `{meta.get('suite', 'unrecorded')[:12]}` · "
          f"{limits.turn_limit} turn cap · {limits.token_limit:,} token threshold · {limits.time_limit}s per attempt · "
          f"{output_limit} output tokens per call · reasoning {log.plan.config.reasoning_effort or 'provider default'}\n")
    if meta.get("grading_suite"):
        print(f"Regraded from saved attempts with suite `{meta['grading_suite'][:12]}`.\n")
    print("| Task | Attempt | Result | Reference delivery | Turns | Tokens in / out | Seconds | Failed checks |")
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
    seconds: float = 0


def read_condition(path: Path) -> Condition:
    log = read_eval_log(path, header_only=True)
    meta = log.eval.metadata or {}
    if log.status != "success" or not meta.get("suite") or not meta.get("tasks"):
        raise ValueError(f"{path.name} needs a complete run with suite and task metadata")
    if "condition" in meta:
        name = meta["condition"]
        documents = meta.get("documents") or {}
        delivery = "none" if name == "bare" else "system prompt"
        if (name not in CONDITIONS or meta.get("delivery") != delivery or not isinstance(documents, dict)
                or set(documents) != {"tutorial", "skill"}
                or not all(isinstance(v, str) and re.fullmatch(r"[a-f0-9]{64}", v) for v in documents.values())):
            raise ValueError(f"{path.name} has invalid condition, delivery or document fingerprints")
    else:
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
        condition.seconds += sample.total_time or 0
        if sample.limit:
            condition.limited += 1
        elif grade.value == CORRECT:
            condition.passes[sample.id] += 1
    if pending:
        raise ValueError(f"{path.name} is missing {len(pending)} attempts")
    return condition


def check_match(first: Condition, second: Condition) -> None:
    a, b = first.log.eval, second.log.eval
    for field in ("suite", "tasks", "grading_suite", "documents"):
        if a.metadata.get(field) != b.metadata.get(field):
            raise ValueError(f"Different {field} in {first.path.name} and {second.path.name}")
    if a.model != b.model or a.config != b.config or first.log.plan.config != second.log.plan.config:
        raise ValueError("Model, evaluation limits, parallelism and generation settings must match")


def compare_pair(first: Condition, second: Condition) -> tuple[str, str]:
    control, skill = (first, second) if first.log.eval.metadata["skill"] == "without" else (second, first)
    check_match(control, skill)
    b = skill.log.eval
    meta = b.metadata
    if control.log.eval.metadata["skill"] != "without" or meta["skill"] == "without":
        raise ValueError("Supply one run without the skill and one with the skill")
    generation = skill.log.plan.config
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


def historical_comparison(runs: list[Condition]) -> str:
    if len(runs) % 2:
        raise ValueError("Pass a pair of .eval files for each model")
    overview = [
        "# Covmap skill comparison", "",
        "Each row compares matched runs. Limited attempts count as failures. "
        "The token ratio includes cached input and divides usage with the skill by usage without it.", "",
        "| Model | Reasoning | Without | With | Δ percentage points | Token ratio |",
        "|---|---|---:|---:|---:|---:|",
    ]
    details = []
    for a, b in zip(runs[::2], runs[1::2]):
        summary, detail = compare_pair(a, b)
        overview.append(summary)
        details.append(detail)
    return "\n".join([*overview, "", *details])


def matched_groups(runs: list[Condition]) -> dict[str, dict[str, Condition]]:
    groups: dict[str, dict[str, Condition]] = {}
    for run in runs:
        model = run.log.eval.model
        name = run.log.eval.metadata.get("condition")
        if name is None:
            raise ValueError("Compare historical pairs separately from three-condition runs")
        group = groups.setdefault(model, {})
        if name in group:
            raise ValueError(f"Duplicate {name} run for {model}")
        group[name] = run
    for model, group in groups.items():
        if missing := set(CONDITIONS) - group.keys():
            raise ValueError(f"{model} is missing {', '.join(sorted(missing))}")
        check_match(group["bare"], group["tutorial"])
        check_match(group["bare"], group["skill"])
    return groups


def add_model(paths: list[Path], label: str, size: float | None) -> None:
    label = label.strip()
    if not label or len(paths) != 3:
        raise ValueError("Supply a model label and exactly three logs (bare, tutorial, skill)")
    if size is not None and not (0 < size < math.inf):
        raise ValueError("Model size must be a positive, finite number of billions of parameters")
    groups = matched_groups([read_condition(path) for path in paths])
    (model, group), = groups.items()
    log = group["bare"].log
    config = log.eval.config
    tasks = log.eval.metadata["tasks"]
    if model.startswith("mockllm/") or tasks != [p.parent.name for p in BASELINE] or len(tasks) != 14:
        raise ValueError("Use a live model on all 14 baseline tasks in default order")
    if (config.epochs, config.turn_limit, config.token_limit, config.time_limit,
            log.plan.config.max_tokens) != (5, 24, 300_000, 120, 1200):
        raise ValueError("Use --epochs 5 and the default turn, token, time and output limits")
    with RESULTS.open(encoding="utf-8", newline="") as file:
        for row in csv.DictReader(file):
            if row["model"].casefold() == label.casefold() or row["model_id"] == model:
                raise ValueError(f"{row['model']} is already in {RESULTS.name}")
    n = len(tasks) * config.epochs
    with RESULTS.open("a", encoding="utf-8", newline="") as file:
        writer = csv.writer(file, lineterminator="\n")
        for name in CONDITIONS:
            run = group[name]
            writer.writerow([label, f"{size:g}" if size else "", name, n, run.passes.total(),
                             run.tokens, round(run.seconds / n, 4), model, run.log.eval.task_id[:8]])


def comparison(paths: list[Path]) -> str:
    if not paths:
        raise ValueError("Supply bare, tutorial and skill logs for each model")
    runs = [read_condition(path) for path in paths]
    if all("condition" not in run.log.eval.metadata for run in runs):
        return historical_comparison(runs)

    overview = [
        "# Covmap documentation comparison", "",
        "Pass counts and differences in percentage points. Limited attempts count as failures.", "",
        "| Model | Reasoning | Bare | Tutorial | Skill | Tutorial − bare | Skill − bare | Skill − tutorial |",
        "|---|---|---:|---:|---:|---:|---:|---:|",
    ]
    details = []
    for model, group in matched_groups(runs).items():
        bare, tutorial, skill = (group[name] for name in CONDITIONS)
        meta = bare.log.eval.metadata
        config = bare.log.eval.config
        generation = bare.log.plan.config
        epochs = config.epochs or 1
        n = len(meta["tasks"]) * epochs
        base = bare.passes.total()
        tutorial_passes = tutorial.passes.total()
        skill_passes = skill.passes.total()
        effort = generation.reasoning_effort or "provider default"
        overview.append(f"| {model} | {effort} | {base}/{n} | {tutorial_passes}/{n} | {skill_passes}/{n} | "
                        f"{100 * (tutorial_passes - base) / n:+.1f} | {100 * (skill_passes - base) / n:+.1f} | "
                        f"{100 * (skill_passes - tutorial_passes) / n:+.1f} |")
        docs = meta["documents"]
        details.extend([
            f"## {model} · reasoning {effort}", "",
            f"Suite `{meta['suite'][:12]}` · tutorial `{docs['tutorial'][:12]}` · skill `{docs['skill'][:12]}`",
            f"· {epochs} epoch{'s' if epochs != 1 else ''} · {config.turn_limit} turns · {config.token_limit:,} tokens "
            f"· {generation.max_tokens:,} output per call · {config.time_limit}s · {config.max_samples} parallel", "",
            "| Condition | Pass rate | Limited | Seconds | Total tokens | Tokens per pass |",
            "|---|---:|---:|---:|---:|---:|",
        ])
        for name in CONDITIONS:
            run = group[name]
            stats = run.log.stats
            elapsed = datetime.fromisoformat(stats.completed_at) - datetime.fromisoformat(stats.started_at)
            count = run.passes.total()
            cost = f"{run.tokens/count:,.0f}" if count else "—"
            details.append(f"| {name.title()} | {count/n:.1%} | {run.limited} | {elapsed.total_seconds():.1f} | "
                           f"{run.tokens:,} | {cost} |")
        details.extend(["", "| Task | Bare | Tutorial | Skill |", "|---|---:|---:|---:|"])
        for task in meta["tasks"]:
            counts = " | ".join(f"{group[name].passes[task]}/{epochs}" for name in CONDITIONS)
            details.append(f"| {task} | {counts} |")
        details.append("")
        details.extend(f"- {name.title()} `{group[name].path.name}`" for name in CONDITIONS)
        details.append("")
    return "\n".join([*overview, "", *details])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--compare", action="store_true", help="Compare bare, tutorial and skill logs per model, or historical pairs.")
    mode.add_argument("--add-model", metavar="LABEL", help="Append one model's three baseline logs to results.csv.")
    parser.add_argument("--parameters-b", type=float, help="Total parameters in billions for --add-model, if known.")
    parser.add_argument("logs", nargs="*", type=Path, help="Specific .eval files. Default: all saved evaluation runs.")
    args = parser.parse_args()
    if args.parameters_b is not None and args.add_model is None:
        parser.error("--parameters-b requires --add-model")
    if args.compare or args.add_model is not None:
        try:
            if args.compare:
                print(comparison(args.logs))
            else:
                add_model(args.logs, args.add_model, args.parameters_b)
                print(f"Updated {RESULTS}. Rebuild with uv run skill_playground/plot.py")
        except ValueError as error:
            parser.error(str(error))
    else:
        paths = args.logs or sorted(LOG_DIR.glob("*.eval"), reverse=True)
        if not paths:
            print("No playground evaluations recorded yet.")
        for path in paths:
            print_run(path)
