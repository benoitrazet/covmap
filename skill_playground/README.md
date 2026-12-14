# Does SKILL.md help an agent use covmap?

Run the same 14 tasks with and without [SKILL.md](../SKILL.md). The open-source
Inspect AI ReAct agent chooses commands and reports its answer. Each task
starts from a small, independent fixture. The [tutorial](../tutorial/TUTORIAL.md)
walks a human through related workflows in one continuous workspace.

**Start with the local check** from the repository root. It needs Docker
Compose v2 and `uv`. The first run may download dependencies and build images.

```sh
uv run skill_playground/run.py --check --compare T1 T9
```

Expect zero passes in both conditions. A mock agent takes no action. Success
means the graders rejected it and the attempts used isolated workspaces.

## Run a live experiment

Live runs send model inputs to the selected provider and incur usage charges.
For Bedrock, set `AWS_BEARER_TOKEN_BEDROCK` on the host. The region comes
from `AWS_REGION`, then `AWS_DEFAULT_REGION`, then `us-east-1`.

```sh
# Optional model and tool-calling check, independent of Docker
uv run skill_playground/bedrock_check.py --model openai/bedrock/gpt-6-luna

# Two attempts on one task, using the default Luna model
uv run skill_playground/run.py --compare T1

# Three models × 14 tasks × 3 epochs × 2 conditions = 252 attempts
uv run skill_playground/run.py --compare --epochs 3 --reasoning-effort low \
  --model openai/bedrock/gpt-6-luna \
  --model openai-api/bedrock/openai.gpt-oss-20b \
  --model openai-api/bedrock/openai.gpt-oss-120b
```

Omit task IDs for all 14 tasks. Repeat `--model` for multiple Inspect model IDs.
The `openai-api/bedrock/` prefix selects the Bedrock Mantle Chat Completions
endpoint. Other Inspect providers may need extra SDKs and credentials.
Models must support tool calls and report token usage. Luna defaults to
low reasoning effort. Other models use their provider default unless specified.

## Read the results

`--compare` runs each model first without the skill and then with it.
The runner prints a Markdown comparison and saves it beside the first
`.eval` transcript under `skill_playground/_runs/evals/`. Local checks go to
`_runs/checks/`. Both directories are ignored by Git.

- **Δ percentage points** measures the change in pass rate for that model.
  Every task has equal weight. A timeout, turn limit or token limit counts
  as a failed attempt. Harness errors invalidate the comparison.
- **Token ratio** shows how much total usage changed. Tokens per pass
  divides all tokens, including failed attempts and cached input, by passes.
  Provider pricing and caching determine the actual bill.
- **Task rows** show where the difference came from. Epochs are fresh
  attempts. They do not share a random seed between conditions. Treat small
  differences as exploratory and inspect the transcripts for grading errors.

See the [historical baseline](BASELINE.md) for the original five comparisons.
To inspect or recompute results without calling a model, use saved logs.

```sh
# Supply two paths per model in either order, keeping each pair together
uv run skill_playground/report.py --compare control.eval skill.eval

# Detailed failures for specific runs, or omit paths for all saved evaluations
uv run skill_playground/report.py control.eval skill.eval
uvx --from inspect-ai==0.3.292 inspect view --log-dir skill_playground/_runs/evals
```

Paired reporting checks model, generation settings, suite fingerprint, ordered
tasks, epochs, limits and parallelism within each pair. It rejects missing,
duplicate, errored or unscored attempts and older file-based skill delivery.
The suite fingerprint covers the Rust sources, build inputs, harness, prompts,
fixtures, setup and graders. The skill has its own fingerprint. Keep the same
suite and budgets when comparing skill revisions.

## Experimental controls

Each attempt runs in a fresh, network-disabled Docker container with the local
release binary, no host mounts and no provider credentials. Only the host
Inspect process calls the model. The agent can use `covmap`, a few file readers,
`git status` and a tool to write `.covmap/include`. Commands take literal arguments.

Both conditions get the same user prompt, workspace, tools and budgets. The
skill condition adds the full skill to the system prompt. The grader checks
every recorded model input for it. Running without `--compare` selects only
the skill condition. Add `--without-skill` for the control alone.

| Option | Default | Scope |
|---|---:|---|
| `--epochs` | 1 | Fresh attempts per task and condition |
| `--max-samples` | 2 | Concurrent attempts within one condition |
| `--turns` | 24 | Model calls per attempt |
| `--tokens` | 300000 | Cumulative usage, checked after each response |
| `--output-tokens` | 1200 | Output per call, including reasoning |
| `--seconds` | 120 | Wall time per attempt |

The full skill costs input tokens on every turn. A high reasoning budget can
also exhaust the output cap before the first tool call. The high-effort
baseline used `--reasoning-effort high --turns 48 --tokens 600000
--output-tokens 16000 --seconds 900`. Throttled calls are not retried.
Inspect tears down each container after grading. A separate timer stops
leftover containers after twice `--seconds` if the host process exits early.

## Task coverage

| Task | Workflow | Related tutorial sections |
|---|---|---|
| T1 | Select files, cover two projects and split by heading | 1–3 |
| T2 | Link each heading to its implementation with rationale | 9 |
| T3 | Repair drift and broken hash links | 12, 15 |
| T4 | Isolate an inline sentence and link it | 5, 9 |
| T5 | Keep a named link through an edit | 7, 12 |
| T6 | Remap boundaries after insertion | 13 |
| T7 | Recover a moved section and preserve its link | 14 |
| T8 | Audit a covering with a resumable iterator | 11 |
| T9 | Trace handlers, authentication and a shared endpoint | 10, 10b |
| T10 | Repair a rename and remove a temporary connection | 9 |
| T11 | Hydrate the cache, split atomically and label | 3, 6, 11c |
| T12 | Restore a Git-tracked mapping in a different clone layout | Extends 9, 11c |
| T13 | Remove a covering while retaining its iterator | 11b |
| T14 | Review frozen links after removing a peer binding | 11 |

## Maintain the suite

Add a directory named `T<number>_<name>/`. Only `PROMPT.md` becomes the
user message. Inspect copies `fixture/` into `/work` and runs optional
`setup.sh` before the first call. Keep worked examples in `TASK.md` on the host.

After the attempt, the runner streams `grade.sh` into Bash in the same
workspace. It receives `AGENT_ANSWER` and `COVMAP_TRACE` (successful covmap
commands in order, excluding help). Print `  FAIL  <reason>` for each failure,
finish with `N passed, M failed` and exit 0 for pass or 1 for fail. A pass
also requires a successful covmap command and a final answer. Some prose
checks use patterns, so inspect unexpected failures before drawing conclusions.

```sh
cargo build --release
python3 skill_playground/test_graders.py
uv run skill_playground/test_report.py
uv run skill_playground/run.py --check --compare --epochs 2 --max-samples 4
```
