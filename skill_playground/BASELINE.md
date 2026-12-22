# Historical benchmark · 30 November 2026

The five completed comparisons below used the full system-prompt skill
`d07f773e299b` and Inspect AI's ReAct agent. Each condition ran 14 tasks
three times, for 420 attempts across the table. Each row compares the
same model, settings and suite. Limits count as failures. The token ratio
is total tokens with the skill divided by total tokens without it.

| Model | Reasoning | Without | With | Δ percentage points | Token ratio |
|---|---|---:|---:|---:|---:|
| openai/bedrock/gpt-6-luna | low | 32/42 | 36/42 | +9.5 | 3.13× |
| openai-api/bedrock/openai.gpt-oss-20b | low | 7/42 | 14/42 | +16.7 | 7.68× |
| openai-api/bedrock/openai.gpt-oss-120b | low | 5/42 | 12/42 | +16.7 | 7.05× |
| openai-api/bedrock/openai.gpt-oss-20b | high | 6/42 | 18/42 | +28.6 | 1.49× |
| openai-api/bedrock/openai.gpt-oss-120b | high | 17/42 | 24/42 | +16.7 | 1.81× |

All five comparisons gained passes. The gains differed by task. On Luna,
T7 went from 0/3 to 3/3 while T1 went from 3/3 to 1/3. The T1 transcripts
also illustrate why these small samples need review. One attempt produced
the requested partition using coverings named `spec` and `impl` and failed
a check for `main`.

**Keep these scores separate from new runs.** They retain the original
grading decisions. The current suite accepts custom covering names, resolves
named links, handles more verdict phrasing and clarifies task requirements.
Use a new matched pair to assess changes to the skill.

## Settings

| Effort | Turns | Tokens | Output per call | Seconds |
|---|---:|---:|---:|---:|
| Low | 24 | 300,000 | 1,200 | 120 |
| High | 48 | 600,000 | 16,000 | 900 |

GPT-OSS 20B at low effort used suite `28e87b9b34f0` and two concurrent
attempts. The other four pairs used `98b8832ec814` and six concurrent
attempts. The two effort levels also differ in resource budgets, so the
effect of reasoning effort alone cannot be inferred from these runs.

## Reproduce the analysis

The original transcripts are local, Git-ignored artifacts. If they are
available, the following command selects the ten logs by unique run ID
prefix and regenerates the table, per-task results and token totals.
For a fresh experiment, follow the [playground guide](README.md).

```sh
logs=skill_playground/_runs/evals
uv run skill_playground/report.py --compare \
  "$logs"/*_3UP8huNB*.eval "$logs"/*_CntqD5j5*.eval \
  "$logs"/*_ErjKz6gy*.eval "$logs"/*_7zjyBxAL*.eval \
  "$logs"/*_aULccvzF*.eval "$logs"/*_hdXhF36R*.eval \
  "$logs"/*_fpCLAKPa*.eval "$logs"/*_BeZyur7d*.eval \
  "$logs"/*_KVQsB86B*.eval "$logs"/*_ggVmzVQC*.eval
```
