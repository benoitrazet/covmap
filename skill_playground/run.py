# /// script
# requires-python = ">=3.11"
# dependencies = ["inspect-ai==0.3.292", "openai==3.60.0"]
# ///
"""Compare bare, tutorial and skill conditions on covmap tasks."""

import argparse
import hashlib
import os
import re
import shlex
from pathlib import Path, PurePosixPath

from inspect_ai import Task, eval
from inspect_ai.agent import AgentState, react
from inspect_ai.dataset import Sample
from inspect_ai.event import ModelEvent
from inspect_ai.log import transcript
from inspect_ai.model import GenerateConfig
from inspect_ai.scorer import CORRECT, INCORRECT, Score, accuracy, scorer
from inspect_ai.tool import Tool, ToolError, tool
from inspect_ai.util import LimitExceededError, sample_limits, sandbox

from bedrock_check import DEFAULT_MODEL, add_model_options, playground_model, reasoning_effort
from report import BASELINE, CONDITIONS, LOG_DIR, comparison, print_run, successful_commands

HERE = Path(__file__).resolve().parent
DOCUMENTS = {"tutorial": HERE.parent / "tutorial/TUTORIAL.md", "skill": HERE.parent / "SKILL.md"}
RECENT_MODELS = {
    DEFAULT_MODEL: "low",
    "openai-api/bedrock/openai.gpt-oss-20b": "low",
    "openai-api/bedrock/openai.gpt-oss-120b": "low",
    "openai-api/bedrock/qwen.qwen3-coder-next": None,
    "openai-api/bedrock/google.gemma-4-26b-a4b": None,
    "openai-api/bedrock/nvidia.nemotron-nano-3-30b": None,
    "openai-api/bedrock/google.gemma-4-e2b": None,
}
CHALLENGES = list(HERE.glob("C[0-9]*_*/PROMPT.md"))


def suite_digest(selected: list[Path]) -> str:
    root = HERE.parent
    paths = [root / name for name in ("Cargo.toml", "Cargo.lock", "Dockerfile")]
    paths.extend((root / "src").rglob("*.rs"))
    paths.extend([Path(__file__), HERE / "compose.yaml", HERE / "bedrock_check.py", HERE / "report.py"])
    for prompt in selected:
        paths.extend([prompt, *prompt.parent.glob("*.sh"), *(prompt.parent / "fixture").rglob("*")])
    digest = hashlib.sha256()
    for path in sorted(paths):
        if path.is_file() and path.name != ".DS_Store":
            digest.update(str(path.relative_to(root)).encode() + b"\0" + hashlib.sha256(path.read_bytes()).digest())
    return digest.hexdigest()


def sample(prompt: Path) -> Sample:
    task = prompt.parent
    fixture = task / "fixture"
    files = {
        str(path.relative_to(fixture)): str(path)
        for path in fixture.rglob("*") if path.is_file() and path.name != ".DS_Store"
    }
    setup = task / "setup.sh"
    return Sample(id=task.name, input=prompt.read_text(), files=files,
                  setup=str(setup) if setup.exists() else None)


def workdir(path: str) -> str:
    directory = PurePosixPath("/work") / path
    if ".." in directory.parts or not directory.is_relative_to("/work"):
        raise ToolError("Choose a directory within /work.")
    return str(directory)


@tool(parallel=False)
def command() -> Tool:
    async def execute(argv: list[str], cwd: str = ".") -> str:
        """Run one command directly, with literal arguments and no shell expansion.

        Args:
          argv: Argument list starting with covmap, ls, cat, nl, head, tail, grep,
            or git status. For example ["covmap", "status"].
          cwd: Working directory relative to the task workspace /work.
        """
        git_status = argv in (["git", "status"], ["git", "status", "--short"], ["git", "status", "--porcelain"])
        if not argv or (argv[0] not in {"covmap", "ls", "cat", "nl", "head", "tail", "grep"} and not git_status):
            raise ToolError("Choose one of the documented commands.")
        result = await sandbox().exec(argv, cwd=workdir(cwd), timeout=10, timeout_retry=False)
        return f"exit {result.returncode}\n{result.stdout}{result.stderr}"

    return execute


@tool(parallel=False)
def write_include() -> Tool:
    async def execute(cwd: str, content: str) -> str:
        """Set a repository's tracked positive input-selection policy.

        Args:
          cwd: Repository directory relative to /work.
          content: Complete text to write to .covmap/include.
        """
        # tee requires the repository to have been initialized already.
        result = await sandbox().exec(["tee", ".covmap/include"], cwd=workdir(cwd),
                                      input=content, timeout=10, timeout_retry=False)
        return f"exit {result.returncode}\n{result.stdout}{result.stderr}"

    return execute


async def next_turn(state: AgentState) -> bool:
    if not state.output.message.tool_calls:
        return False
    if not state.output.usage or not state.output.usage.total_tokens:
        raise RuntimeError("The provider returned no token usage. Cannot enforce the token budget.")
    # Inspect meters turns after generation. Stop before purchasing the next one.
    budget = sample_limits().turn
    if budget.limit is not None and budget.usage >= budget.limit:
        raise LimitExceededError("turn", value=budget.usage, limit=budget.limit, source=budget)
    return True


def instructions(condition: str, documents: dict[str, str]) -> str:
    prompt = "Complete the user's task in /work. Use the tools, then report the result."
    if condition != "bare":
        prompt += "\n\nUse the following covmap reference to complete the task.\n\n" + documents[condition]
    return prompt


def verify_delivery(condition: str, documents: dict[str, str], calls: list[ModelEvent]) -> None:
    expected = set() if condition == "bare" else {condition}
    if not calls:
        raise RuntimeError("No model inputs to verify.")
    for call in calls:
        present = {name for name, content in documents.items()
                   if any(msg.role == "system" and content in msg.text for msg in call.input)}
        if present != expected:
            raise RuntimeError(f"Expected {condition} condition, found documents {sorted(present)}.")


@scorer(metrics=[accuracy()])
def grade(condition: str, documents: dict[str, str], check_isolation: bool = False):
    async def score(state, target):
        calls = [event for event in transcript().events if isinstance(event, ModelEvent)]
        verify_delivery(condition, documents, calls)
        if state.output.stop_reason == "model_length":
            raise RuntimeError("The model context window could not fit the evaluation input.")
        # One line per successful operation, even when a rationale contains paragraphs.
        trace = [shlex.join(argv[1:]).replace("\n", "\\n")
                 for argv in successful_commands(state.messages)
                 if argv[:1] == ["covmap"] and not {"--help", "-h"}.intersection(argv)]
        answer = state.output.completion.strip() if state.output.choices and not state.output.message.tool_calls else ""
        script = HERE / str(state.sample_id) / "grade.sh"
        result = await sandbox().exec(
            ["bash", "-s"], input=script.read_bytes(), cwd="/work", timeout=30,
            env={"AGENT_ANSWER": answer, "COVMAP_TRACE": "\n".join(trace)}, timeout_retry=False,
        )
        if result.returncode not in (0, 1) or not re.search(r"^\d+ passed, \d+ failed$", result.stdout, re.M):
            raise RuntimeError(f"{script.parent.name} grader failed to run:\n{result.stdout}{result.stderr}")
        missing = []
        if not trace:
            missing.append("no successful covmap command")
        if not answer:
            missing.append("no final answer")
        failures = re.findall(r"^  FAIL  (.+)$", result.stdout, re.M) + missing
        metadata = {"failed_checks": failures, "rubric_passed": result.success}
        if check_isolation:
            # Every mock attempt claims the same path after grading. It stays until teardown.
            probe = await sandbox().exec(
                ["sh", "-c", "mkdir /work/.covmap-playground-isolation-check && cat /etc/hostname"],
                timeout=10, timeout_retry=False,
            )
            if not probe.success or not probe.stdout.strip():
                raise RuntimeError(f"Workspace isolation check failed: {probe.stderr.strip()}")
            metadata["container_hostname"] = probe.stdout.strip()
        return Score(value=CORRECT if result.success and not missing else INCORRECT,
                     answer=answer, explanation=result.stdout + "\n".join(missing), metadata=metadata)

    return score


def positive(raw: str) -> int:
    value = int(raw)
    if value < 1:
        raise argparse.ArgumentTypeError("expected a positive integer")
    return value


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    add_model_options(parser, multiple=True)
    parser.add_argument("tasks", nargs="*", help="Task IDs or names, e.g. T1 T9 or C1 C2 C3. Default: baseline only.")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--compare", action="store_true", help="Run bare, tutorial and skill for each model.")
    mode.add_argument("--condition", choices=CONDITIONS, default="skill", help="Single condition (default: skill).")
    mode.add_argument("--without-skill", dest="condition", action="store_const", const="bare",
                      help="Alias for --condition bare.")
    parser.add_argument("--recent-models", action="store_true",
                        help="Include the recent Bedrock models alongside any explicit --model values.")
    parser.add_argument("--check", action="store_true", help="Test isolation, setup and grading with a no-action mock model.")
    parser.add_argument("--turns", type=positive, default=24)
    parser.add_argument("--tokens", type=positive, default=300_000, help="Cumulative input and output per attempt.")
    parser.add_argument("--output-tokens", type=positive, default=1200, help="Max output per model call.")
    parser.add_argument("--seconds", type=positive, default=120,
                        help="Attempt time limit. Each container stops itself after twice this.")
    parser.add_argument("--epochs", type=positive, default=1, help="Independent attempts per task.")
    parser.add_argument("--max-samples", type=positive, default=2,
                        help="Attempts running at once, each in its own container.")
    args = parser.parse_args()
    by_name = {key: p for p in BASELINE + CHALLENGES for key in (p.parent.name, p.parent.name.split("_")[0])}
    if unknown := set(args.tasks) - by_name.keys():
        parser.error(f"Unknown tasks: {', '.join(sorted(unknown))}")
    selected = list(dict.fromkeys(by_name[key] for key in args.tasks)) if args.tasks else BASELINE
    if args.check and (args.model or args.recent_models):
        parser.error("--check uses a mock model. Omit --model and --recent-models.")
    models = list(RECENT_MODELS if args.recent_models else ()) + (args.model or [])
    if not models:
        models = [DEFAULT_MODEL]
    if len(set(models)) != len(models):
        parser.error("Each --model must be distinct. Use --epochs for repetitions.")
    documents = {}
    for label, path in DOCUMENTS.items():
        documents[label] = path.read_bytes().decode("utf-8")
        if not documents[label].strip():
            parser.error(f"{path.name} is empty.")
    conditions = CONDITIONS if args.compare else [args.condition]
    paths = []
    for name in models:
        for condition in conditions:
            paths.append(run_condition(args, name, selected, condition, documents))
    if args.compare:
        report = comparison(paths)
        output = paths[0].with_suffix(".md")
        output.write_text(report)
        print(report)
        print(f"Saved comparison to {output}")


def run_condition(args, name: str, selected: list[Path], condition: str, documents: dict[str, str]) -> Path:
    effort = args.reasoning_effort
    if args.recent_models and effort is None:
        effort = RECENT_MODELS.get(name)
    task = Task(
        name="covmap_playground",
        dataset=[sample(prompt) for prompt in selected],
        sandbox=("docker", str(HERE / "compose.yaml")),
        solver=react(prompt=instructions(condition, documents), tools=[command(), write_include()], submit=False,
                     on_continue=next_turn, retry_refusals=0),
        scorer=grade(condition, documents, check_isolation=args.check),
        epochs=args.epochs, turn_limit=args.turns, token_limit=args.tokens,
        time_limit=args.seconds, fail_on_error=False,
        config=GenerateConfig(max_tokens=args.output_tokens, max_tool_output=16000,
                              reasoning_effort=reasoning_effort(name, effort), max_retries=0),
        metadata={"condition": condition, "delivery": "none" if condition == "bare" else "system prompt",
                  "documents": {k: hashlib.sha256(v.encode()).hexdigest() for k, v in documents.items()},
                  "suite": suite_digest(selected), "tasks": [p.parent.name for p in selected]},
    )
    # Inspect starts the attempt clock after the container is up and gives grading half the
    # time limit again. Twice the limit covers both, so the timer only fires on a leftover container.
    os.environ["COVMAP_PLAYGROUND_LIFETIME"] = str(2 * args.seconds)
    directory = HERE / "_runs" / "checks" if args.check else LOG_DIR
    model = "mockllm/model" if args.check else playground_model(name)
    (log,) = eval(task, model=model, log_dir=str(directory), display="plain", max_samples=args.max_samples,
                  retry_on_error=0, sandbox_cleanup=True)
    if not args.compare or log.status != "success":
        print_run(log.location)
    if log.status != "success" or len(log.samples or []) != len(selected) * args.epochs:
        raise SystemExit(2)
    for attempt in log.samples:
        if attempt.error or not attempt.scores:
            raise SystemExit(f"Invalid attempt {attempt.id}, see {log.location}")
        if args.check and (attempt.limit or attempt.scores["grade"].metadata["rubric_passed"]):
            raise SystemExit("A no-action attempt must finish and fail the rubric.")
    if args.check:
        containers = {attempt.scores["grade"].metadata["container_hostname"] for attempt in log.samples}
        if len(containers) != len(log.samples):
            raise SystemExit("Isolation check failed: multiple attempts used the same container hostname.")
        print(f"Isolation check passed for {len(containers)} distinct containers and workspaces.")
    return Path(log.location)


if __name__ == "__main__":
    main()
