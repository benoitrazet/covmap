# Covmap skill results

![Model size, success rate and mean tokens per attempt by condition](results.png)

### Explore the benchmark

Run `uv run skill_playground/plot.py` from the repository root, then open
`skill_playground/_runs/frontier.html` in a browser. The script rebuilds
the charts from [the aggregate data](results.csv) without calling Bedrock.
Each row records the provider model ID and the first eight characters of
the Inspect evaluation ID found at the end of the log filename.
All points cover 14 tasks with five attempts each. Dashes in the overview
mean a condition was never run or a size was unavailable.

See [Add a model](README.md#add-a-model) to extend both charts from a new run.

**3D · Model size** compares success rate, model size and mean tokens per
attempt. Size counts total parameters, including embeddings for Gemma E2B.
Luna has no verified size and appears in **Success vs tokens** and
**Gain over Bare**. Token averages include cached input and failed attempts.

The default view compares **Bare** (gray), **Tutorial** (blue) and
**Skill** (green). Toggle each condition separately or choose **Global**
to compare all runs with data for the displayed axes. A diamond marks a
run where no other run in the comparison improves one displayed metric
without worsening another. The 2D views recalculate this using only the
two visible axes.

**Smooth surface** shows the trend in the best measured success rate
within each pair of budget limits. The 3D view uses a logarithmic scale
for size and a linear scale for tokens. A Gaussian blur softens
the steps between budgets. Contours are 10 percentage points apart.
The surface can sit above or below individual runs, especially where
measurements are sparse. Use the diamonds for exact comparisons.

**Link to Bare** connects each
reference to the same model's control. **Gain over Bare** shows those
changes in percentage points. Hover for the change in tokens per attempt.

### December 2026 findings from 2,030 attempts

- Skill improved on Bare for all 12 models, with 371 passes out of 840
  (44.2%) versus 163 (19.4%). Mean tokens per attempt rose from 33.0k to
  126.6k. GPT-OSS 20B with Skill passed 41.4%, ahead of GPT-OSS 120B
  with Skill at 37.1%, while using about 6% more tokens per attempt.
- Only the five December 19 models ran all three conditions. On these,
  Tutorial led at 60.9%, followed by Skill at 52.0% and Bare at 22.9%.
  Skill used 7.5% fewer tokens per attempt than Tutorial. Tutorial still
  yielded more passes per million tokens (4.29 versus 3.96).
- The highest observed success was Luna with Skill (91.4%, 88.1k tokens
  per attempt). Bare Luna passed 85.7% at 31.3k tokens. Luna has no
  Tutorial result. Reasoning settings, harness versions and host load
  varied between batches, so comparisons within a model are most useful.

## 19 December 2026 · Five new Bedrock models

Both references improved pass rates over bare on all five models.
The tutorial led on four models. Nemotron 3 Super passed eight more
attempts with the skill than with the tutorial. MiniMax's three-pass
difference is small given five attempts per task.

| Model | Bare | Tutorial | Skill | Skill − tutorial (points) |
|---|---:|---:|---:|---:|
| Gemma 4 31B | 20/70 (28.6%) | 54/70 (77.1%) | 38/70 (54.3%) | −22.9 |
| Qwen3 Next 80B | 19/70 (27.1%) | 48/70 (68.6%) | 36/70 (51.4%) | −17.1 |
| MiniMax M2.5 | 15/70 (21.4%) | 48/70 (68.6%) | 45/70 (64.3%) | −4.3 |
| Nemotron 3 Super | 14/70 (20.0%) | 35/70 (50.0%) | 43/70 (61.4%) | +11.4 |
| Qwen3 32B | 12/70 (17.1%) | 28/70 (40.0%) | 20/70 (28.6%) | −11.4 |
| **Five models** | **80/350 (22.9%)** | **213/350 (60.9%)** | **182/350 (52.0%)** | **−8.9** |

The [heading-links task](T2_link/PROMPT.md) accounts for 16 of the
tutorial's 31 extra passes over the skill. Across 25 attempts per condition,
the tutorial passed 18, the skill passed two and bare passed none.
On T12, restoring a clone, the skill led the tutorial 21 to 16.
No model passed T4 in any condition. Several tasks resemble tutorial
examples, so these results measure how well the agents apply those examples.

| Condition | Mean tokens per attempt | Mean seconds per attempt | Attempts hitting limits |
|---|---:|---:|---:|
| Bare | 39,828 | 33.4 | 127/350 |
| Tutorial | 141,773 | 28.0 | 51/350 |
| Skill | 131,203 | 30.5 | 49/350 |

### Experiment record

All 1,050 attempts were scored. The five models ran concurrently in
Bedrock `us-east-1` over 38m 27s from the start of the first evaluation
to the end of the last, excluding preflight checks and image build.
Each model ran bare, tutorial, then skill. Inspect AI 0.3.292 used ReAct,
provider-default reasoning, six concurrent attempts per model, 24 turns,
120 seconds, 300,000 tokens per attempt and 1,200 output tokens per call.
Limits count as failures. All five used suite `7b34cacea548`,
tutorial `06396e39c9b2` and skill `d07f773e299b`.

Recompute the detailed comparison from local logs without provider calls.

```sh
uv run skill_playground/report.py --compare skill_playground/_runs/evals/2026-12-19*.eval
```

This command runs the five live comparisons sequentially and incurs charges.

```sh
uv run skill_playground/run.py --compare --epochs 5 --max-samples 6 \
  --model openai-api/bedrock/google.gemma-4-31b \
  --model openai-api/bedrock/qwen.qwen3-next-80b-a3b-instruct \
  --model openai-api/bedrock/minimax.minimax-m2.5 \
  --model openai-api/bedrock/nvidia.nemotron-super-3-120b \
  --model openai-api/bedrock/qwen.qwen3-32b
```

## 15 December 2026 · Four additional Bedrock models

Qwen3 Coder Next gained 32 passes with the skill. Gemma 4 26B gained 21
and finished its two runs in about a third of Qwen's evaluation time.
Gemma E2B still failed 67 of 70 attempts with the skill.

| Bedrock model | Without skill | With skill | Δ percentage points | Token ratio | Evaluation time |
|---|---:|---:|---:|---:|---:|
| Qwen3 Coder Next | 3/70 (4.3%) | 35/70 (50.0%) | +45.7 | 3.01× | 26m 19s |
| Gemma 4 26B-A4B | 3/70 (4.3%) | 24/70 (34.3%) | +30.0 | 4.55× | 8m 36s |
| Nemotron 3 Nano 30B | 0/70 (0.0%) | 8/70 (11.4%) | +11.4 | 3.70× | 7m 38s |
| Gemma 4 E2B | 1/70 (1.4%) | 3/70 (4.3%) | +2.9 | 11.74× | 6m 47s |

### Task results

Each cell shows passes out of five **without → with** the skill.
All four models improved on T5. None passed T2, T4 or T7 in either condition.
With five attempts per task, small differences are exploratory.

| Task | Qwen | Gemma 26B | Nano | Gemma E2B |
|---|---:|---:|---:|---:|
| T1 Initial covering | 0 → 1 | 0 → 0 | 0 → 0 | 0 → 0 |
| T2 Heading links | 0 → 0 | 0 → 0 | 0 → 0 | 0 → 0 |
| T3 Drift repair | 0 → 1 | 0 → 0 | 0 → 0 | 0 → 0 |
| T4 Inline sentence | 0 → 0 | 0 → 0 | 0 → 0 | 0 → 0 |
| T5 Stable name | 0 → 5 | 0 → 4 | 0 → 3 | 0 → 1 |
| T6 Boundary remap | 0 → 5 | 0 → 3 | 0 → 0 | 0 → 0 |
| T7 Moved section | 0 → 0 | 0 → 0 | 0 → 0 | 0 → 0 |
| T8 Iterator sweep | 0 → 1 | 0 → 5 | 0 → 0 | 0 → 0 |
| T9 API inspection | 1 → 5 | 1 → 3 | 0 → 0 | 0 → 0 |
| T10 Rename and cleanup | 0 → 5 | 0 → 3 | 0 → 0 | 0 → 0 |
| T11 Atomic split | 1 → 3 | 0 → 0 | 0 → 1 | 0 → 0 |
| T12 Clone restore | 0 → 5 | 1 → 1 | 0 → 2 | 0 → 0 |
| T13 Covering removal | 1 → 1 | 1 → 5 | 0 → 2 | 1 → 2 |
| T14 Offline review | 0 → 3 | 0 → 0 | 0 → 0 | 0 → 0 |

### Tool use and resource limits

“Used covmap” counts attempts with at least one successful covmap command
other than help. Qwen supplied a string where the command tool expected an
argument array at least once in all 70 controls and in 17 attempts with
the skill. Gemma E2B rarely executed covmap successfully even though it
never exhausted a budget.

| Model | Used covmap | Turn limit | Time limit | Token limit | Seconds | Total tokens |
|---|---:|---:|---:|---:|---:|---:|
| Qwen | 30 → 70 | 65 → 12 | 1 → 4 | 0 → 1 | 763 → 816 | 4,230,064 → 12,746,170 |
| Gemma 26B | 11 → 62 | 59 → 33 | 0 → 0 | 0 → 0 | 265 → 251 | 2,840,665 → 12,929,857 |
| Nano | 16 → 35 | 35 → 22 | 0 → 0 | 0 → 0 | 223 → 235 | 2,234,881 → 8,275,567 |
| Gemma E2B | 1 → 15 | 0 → 0 | 0 → 0 | 0 → 0 | 186 → 221 | 266,744 → 3,131,801 |

### Experiment record

All 560 attempts were scored. The four model runs overlapped in Bedrock
`us-east-1`, spanning 26m 23s from the first control to the last skill run.
Times above sum the two Inspect evaluations per model. Tokens include cached
input. Provider pricing and caching determine the bill.

Inspect AI 0.3.292 ran ReAct with provider-default reasoning, six concurrent
attempts per model, 24 turns, 120 seconds, 300,000 total tokens and 1,200
output tokens per call. Each model ran the control first, then received
the full skill (`d07f773e299b`) in the system prompt. Neither condition
received the tutorial. Limits count as failures.

Qwen and Nano used suite `619b77c48678`. Gemma used `e34a74a8c6d0` after
Bedrock rejected the optional working directory in strict mode. Both Gemma
conditions used the same corrected route and non-strict schema. The tasks,
graders and budgets stayed identical. The rejected requests and compatibility
probes are excluded. Compare gains within models. The 14 December runs used
different reasoning settings.

The current runner adds the tutorial condition. This command runs the
same four models sequentially under the new design (840 attempts).

```sh
uv run skill_playground/run.py --compare --epochs 5 --max-samples 6 \
  --model openai-api/bedrock/qwen.qwen3-coder-next \
  --model openai-api/bedrock/google.gemma-4-26b-a4b \
  --model openai-api/bedrock/nvidia.nemotron-nano-3-30b \
  --model openai-api/bedrock/google.gemma-4-e2b
```

This command recomputes the comparison from local transcripts without calling Bedrock.

```sh
logs=skill_playground/_runs/evals
uv run skill_playground/report.py --compare \
  "$logs"/*_9nPWQQFN*.eval "$logs"/*_SigtuRt6*.eval \
  "$logs"/*_AjTDo6Bo*.eval "$logs"/*_8xjt9H66*.eval \
  "$logs"/*_Gy9tJV5P*.eval "$logs"/*_Y932gQaV*.eval \
  "$logs"/*_6SSjaumf*.eval "$logs"/*_THXKNm4f*.eval
```

## 14 December 2026 · Luna and GPT-OSS

All three models passed more tasks with the skill. The largest gain was
on GPT-OSS 20B, which passed 23 more attempts. Luna completed ten of the
14 tasks perfectly in both conditions.

### Baseline · 420 attempts

| Bedrock model | Without skill | With skill | Δ percentage points | Token ratio |
|---|---:|---:|---:|---:|
| GPT-6 Luna | 60/70 (85.7%) | 64/70 (91.4%) | +5.7 | 2.82× |
| GPT-OSS 20B | 6/70 (8.6%) | 29/70 (41.4%) | +32.9 | 11.88× |
| GPT-OSS 120B | 10/70 (14.3%) | 26/70 (37.1%) | +22.9 | 6.63× |

Each cell below shows passes out of five **without → with** the skill.

| Task | Luna | 20B | 120B |
|---|---:|---:|---:|
| T1 Initial covering | 3 → 3 | 0 → 1 | 0 → 2 |
| T2 Heading links | 5 → 5 | 0 → 1 | 0 → 2 |
| T3 Drift repair | 5 → 5 | 0 → 0 | 0 → 0 |
| T4 Inline sentence | 1 → 2 | 0 → 0 | 0 → 0 |
| T5 Stable name | 5 → 5 | 1 → 5 | 0 → 5 |
| T6 Boundary remap | 5 → 5 | 0 → 3 | 1 → 5 |
| T7 Moved section | 2 → 4 | 0 → 0 | 0 → 0 |
| T8 Iterator sweep | 5 → 5 | 0 → 3 | 0 → 2 |
| T9 API inspection | 4 → 5 | 1 → 3 | 0 → 0 |
| T10 Rename and cleanup | 5 → 5 | 0 → 1 | 0 → 0 |
| T11 Atomic split | 5 → 5 | 0 → 1 | 0 → 0 |
| T12 Clone restore | 5 → 5 | 0 → 5 | 5 → 5 |
| T13 Covering removal | 5 → 5 | 4 → 5 | 4 → 4 |
| T14 Offline review | 5 → 5 | 0 → 1 | 0 → 1 |

- On T5 both GPT-OSS models reached 5/5 with the skill. Neither model
  passed T3, T4 or T7 in either condition.
- Luna's biggest gain came on T7. It still missed three of five T4
  sentence boundaries with the skill.
- One Luna control failure on T9 (epoch 4) looks like a grading error.
  The answer correctly mapped the source ranges to the two handlers but
  omitted the word `POST`. Giving it credit would reduce Luna's gain to
  3/70 (+4.3 points). The tables retain the recorded grades.

### Optional challenges · 30 additional Luna attempts

| Task | Without skill | With skill |
|---|---:|---:|
| C1 Migrate linked names across projects | 5/5 | 5/5 |
| C2 Resume review of a frozen release | 5/5 | 5/5 |
| C3 Map identical clauses to different functions | 1/5 | 3/5 |
| **Total** | **11/15 (73.3%)** | **13/15 (86.7%)** |

Only C3 distinguished the conditions. In one control attempt Luna found both
cuts but tried to name the two occurrences by their shared hash. Both failed
skill attempts linked the right functions but cut the text at the wrong
positions. The [grader tests](test_graders.py) demonstrate a solution using
file positions. With five attempts per task these differences are exploratory.

### Usage and timing

Values run **without → with**. Times are Inspect wall seconds per condition.
Luna and GPT-OSS runs overlapped on the same host. Total tokens include
cached input, so these ratios cannot determine the bill.

| Run | Seconds | Model calls | Tokens | Turn limits reached |
|---|---:|---:|---:|---:|
| Luna | 337 → 274 | 738 → 610 | 2,190,425 → 6,167,335 | 0 → 0 |
| 20B | 154 → 250 | 599 → 881 | 743,610 → 8,833,338 | 1 → 10 |
| 120B | 166 → 229 | 815 → 865 | 1,256,905 → 8,338,409 | 3 → 4 |
| Luna challenges | 113 → 85 | 217 → 179 | 812,003 → 1,832,663 | 0 → 0 |

### Experiment record

Inspect AI 0.3.292 ran ReAct with low reasoning effort, six concurrent
attempts per run, 24 turns, 120 seconds, 300,000 total tokens and 1,200
output tokens per call. Each model ran without the skill first, then with
the full skill (`d07f773e299b`) in the system prompt. Neither condition
received the tutorial. Limits count as failures. All 450 attempts were scored.

The baseline used revision `4154141` (suite `9e7bcce68839`). Adding
challenge selection changed the runner fingerprint. The same 14 default
tasks then hashed to `8a28cd5dabfe`. The challenge suite was `69c8f92ac1b1`.
Keep these results separate from the [November runs](BASELINE.md).

See the [runner guide](README.md) for live runs. To recompute the comparisons
from the local, Git-ignored transcripts, run from the repository root.

```sh
logs=skill_playground/_runs/evals
uv run skill_playground/report.py --compare \
  "$logs"/*_hTpqDTZz*.eval "$logs"/*_MAvJ5Srb*.eval \
  "$logs"/*_Nhtg4AFF*.eval "$logs"/*_moMY5A4z*.eval \
  "$logs"/*_dVP6BJy7*.eval "$logs"/*_HYMLJPFW*.eval
uv run skill_playground/report.py --compare \
  "$logs"/*_QBKdoEv5*.eval "$logs"/*_a2EDsVGY*.eval
```
