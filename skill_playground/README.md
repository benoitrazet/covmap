# How do the tutorial and skill affect an agent's use of covmap?

The open-source Inspect AI ReAct agent attempts the same 14 tasks under
three conditions. All have access to the covmap CLI and its built-in help.

| Condition | Additional reference in the system prompt |
|---|---|
| Bare | None |
| Tutorial | Full [human walkthrough](../tutorial/TUTORIAL.md) |
| Skill | Full [agent guide](../SKILL.md) |

The tutorial uses one continuous workspace. Each evaluation starts with
an independent fixture. Some tasks closely resemble worked examples, so
the scores measure how well the agent applies those examples to the task.

**Start with the local check** from the repository root. It needs Docker
Compose v2 and `uv`. The first run may download dependencies and build images.

```sh
uv run skill_playground/run.py --check --compare T1 T9
```

Expect zero passes in all three conditions. A mock agent takes no action. Success
means the graders rejected it and the attempts used isolated workspaces.

## Run a live experiment

Live runs send model inputs to the selected provider and incur usage charges.
For Bedrock, set `AWS_BEARER_TOKEN_BEDROCK` on the host. The region comes
from `AWS_REGION`, then `AWS_DEFAULT_REGION`, then `us-east-1`.

```sh
# Optional model and tool-calling check, independent of Docker
uv run skill_playground/bedrock_check.py --model openai/bedrock/gpt-6-luna

# Three attempts on one task using Luna
uv run skill_playground/run.py --compare T1

# Seven models × 14 tasks × 5 epochs × 3 conditions = 1,470 attempts
uv run skill_playground/run.py --compare --recent-models --epochs 5 --max-samples 6

# One condition on a single model
uv run skill_playground/run.py --condition tutorial --model openai-api/bedrock/qwen.qwen3-coder-next T7
```

The `--recent-models` preset uses the seven Bedrock models from December
14–15. See the [December 19 results](RESULTS.md) for the command to run
the five additional models. Luna and GPT-OSS 20B and 120B use low reasoning effort. Qwen3
Coder Next, Nemotron 3 Nano, Gemma 4 26B-A4B and Gemma 4 E2B use provider
defaults. Append `--model PROVIDER/MODEL` to include an eighth model
(1,680 attempts in total). An explicit `--reasoning-effort` overrides the preset.

Omit task IDs for the 14 baseline tasks. To select your own models, repeat
`--model` and omit `--recent-models`.
The `openai-api/bedrock/` prefix selects the Bedrock Mantle Chat Completions
endpoint. The runner routes Gemma 4 through `/openai/v1` with strict tool
schemas disabled so the command's working directory can remain optional.
Other Inspect providers may need extra SDKs and credentials.
Models must support tool calls and report token usage. Luna defaults to
low reasoning effort. Other models use their provider default unless specified.

## Read the results

`--compare` runs bare, tutorial and skill in order for each model.
The runner prints a Markdown comparison and saves it beside the first
`.eval` transcript under `skill_playground/_runs/evals/`. Local checks go to
`_runs/checks/`. Both directories are ignored by Git.

- **Percentage point differences** compare tutorial against bare, skill
  against bare and skill against tutorial for that model.
  Every task has equal weight. A timeout, turn limit or token limit counts
  as a failed attempt. Harness errors invalidate the comparison.
- **Seconds** measures elapsed evaluation time for each condition. Tokens per pass
  divides all tokens, including failed attempts and cached input, by passes.
  Provider pricing and caching determine the actual bill.
- **Task rows** show where the difference came from. Epochs are fresh
  attempts. They do not share a random seed between conditions. Treat small
  differences as exploratory and inspect the transcripts for grading errors.

See the [results and interactive charts](RESULTS.md) for the
three-condition runs and earlier pairs. The [November baseline](BASELINE.md)
uses the earlier two-condition design.
To inspect or recompute results without calling a model, use saved logs.

```sh
# Supply one log per condition for each model in any order
uv run skill_playground/report.py --compare bare.eval tutorial.eval skill.eval

# Historical two-condition logs only, keeping each pair together
uv run skill_playground/report.py --compare control.eval skill.eval

# Detailed failures for specific runs, or omit paths for all saved evaluations
uv run skill_playground/report.py bare.eval tutorial.eval skill.eval
uvx --from inspect-ai==0.3.292 inspect view --log-dir skill_playground/_runs/evals
```

Comparisons require matching model, generation settings, suite fingerprint,
document fingerprints, ordered tasks, epochs, limits and parallelism across
conditions for each model. Missing, duplicate, errored or unscored attempts
invalidate the comparison. Historical pairs remain readable separately.
Run fresh comparisons for all three conditions after a suite change.
The suite fingerprint covers the Rust sources, build inputs, harness and each
selected task's prompt, fixtures, setup and grader. The tutorial and skill
each have a separate fingerprint.

## Add a model

From a fresh checkout, `uv run skill_playground/plot.py` rebuilds the
charts from [results.csv](results.csv). No original transcripts or AWS
credentials are needed for plotting.

To extend the dataset, replace the provider ID, short label and total
parameter count in billions below. Only the first command calls the
provider (210 attempts). On a machine with previous runs, replace the
glob with the three filenames listed in the new comparison.

```sh
uv run skill_playground/run.py --compare --epochs 5 --max-samples 6 --model PROVIDER/MODEL
uv run skill_playground/report.py --add-model "Model name" --parameters-b 32 \
  skill_playground/_runs/evals/*.eval
uv run skill_playground/plot.py
```

Omit `--parameters-b` if size is unknown. The model still appears in
the token and gain charts. Import checks for a complete matched baseline
and rejects duplicate labels and model IDs. Open
`skill_playground/_runs/frontier.html` to review the result. Commit
`skill_playground/results.csv` and `skill_playground/results.png` together.
The HTML and raw logs stay local.

## Experimental controls

Each attempt runs in a fresh, network-disabled Docker container with the local
release binary, no host mounts and no provider credentials. Only the host
Inspect process calls the model. The agent can use `covmap`, a few file readers,
`git status` and a tool to write `.covmap/include`. Commands take literal arguments.

All conditions get the same user prompt, initial workspace, tools and budgets.
The runner uses identical introductory text for either reference. The grader
checks which complete documents appear in every recorded system prompt.
For a single condition use `--condition bare`, `--condition tutorial` or
`--condition skill` (default). The older `--without-skill` flag selects bare.

| Option | Default | Scope |
|---|---:|---|
| `--epochs` | 1 | Fresh attempts per task and condition |
| `--max-samples` | 2 | Concurrent attempts within one condition |
| `--turns` | 24 | Model calls per attempt |
| `--tokens` | 300000 | Cumulative usage, checked after each response |
| `--output-tokens` | 1200 | Output per call, including reasoning |
| `--seconds` | 120 | Wall time per attempt |

The selected reference costs input tokens on every turn. A high reasoning budget can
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

## Optional challenges

Run these separately to keep the baseline comparable across experiments.
Each combines operations from several tutorial sections. The same three
conditions apply to the challenges.

| Task | What makes it harder |
|---|---|
| [C1](C1_migrate_links/PROMPT.md) | Rename both ends of a mapping across projects while preserving shared links and exact multi-paragraph notes. |
| [C2](C2_resume_review/PROMPT.md) | Resume a pending review, revisit a skipped job and judge the frozen settings after the live file changed. |
| [C3](C3_duplicate_clauses/PROMPT.md) | Split two identical clauses at different columns and map each occurrence to its own function. |

```sh
uv run skill_playground/run.py --check --compare C1 C2 C3
uv run skill_playground/run.py --compare --epochs 5 --max-samples 6 C1 C2 C3
```

See [grader tests](test_graders.py) for a working solution and a failing
example for each challenge.

## Maintain the suite

Use `T<number>_<name>/` for a baseline task or `C<number>_<name>/` for
an opt-in challenge. Only `PROMPT.md` becomes the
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
uv run skill_playground/test_plot.py
uv run skill_playground/run.py --check --compare --epochs 2 --max-samples 4
```
