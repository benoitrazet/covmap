# /// script
# requires-python = ">=3.11"
# dependencies = ["inspect-ai==0.3.292", "openai==3.60.0"]
# ///
"""Check that the selected playground model can call a tool and report usage."""

import argparse
import os
import re
import secrets
from pathlib import Path

from inspect_ai import Task, eval, task
from inspect_ai.agent import react
from inspect_ai.dataset import Sample
from inspect_ai.model import GenerateConfig, get_model
from inspect_ai.scorer import CORRECT, match
from inspect_ai.tool import Tool, tool

DEFAULT_MODEL = "openai/bedrock/gpt-6-luna"
LOG_DIR = Path(__file__).resolve().parent / "_runs" / "inspect"


def add_model_options(parser: argparse.ArgumentParser, *, multiple=False) -> None:
    parser.add_argument("--model", action="append" if multiple else "store",
                        default=None if multiple else DEFAULT_MODEL, metavar="PROVIDER/MODEL",
                        help=f"Inspect model identifier. Default: {DEFAULT_MODEL}."
                             + (" Repeat for multiple models." if multiple else ""))
    parser.add_argument("--reasoning-effort", choices=("default", "low", "medium", "high"),
                        help="Default: low for the Luna baseline, provider default for other models.")


def reasoning_effort(model: str, requested: str | None) -> str | None:
    effort = requested or ("low" if model == DEFAULT_MODEL else "default")
    return None if effort == "default" else effort


def playground_model(name: str):
    # For other Inspect providers, leave credentials and routing to that provider.
    if not name.startswith(("openai/bedrock/", "openai-api/bedrock/")):
        return get_model(name)
    key = os.environ.get("AWS_BEARER_TOKEN_BEDROCK")
    if not key:
        raise SystemExit("Set AWS_BEARER_TOKEN_BEDROCK in the host environment.")
    region = os.environ.get("AWS_REGION") or os.environ.get("AWS_DEFAULT_REGION") or "us-east-1"
    if not re.fullmatch(r"[a-z]{2}(?:-[a-z0-9]+)+-\d+", region):
        raise SystemExit("Set AWS_REGION to a valid AWS region name.")
    if name.startswith("openai-api/bedrock/"):
        # Gemma 4's route rejects optional arguments (command.cwd) in strict mode.
        gemma4 = name.startswith("openai-api/bedrock/google.gemma-4-")
        route = "openai/v1" if gemma4 else "v1"
        return get_model(name, api_key=key, api_key_var="AWS_BEARER_TOKEN_BEDROCK",
                         strict_tools=not gemma4,
                         base_url=f"https://bedrock-mantle.{region}.api.aws/{route}")
    return get_model(name, api_key=key, aws_region=region)


@tool
def read_code(code: str) -> Tool:
    async def execute() -> str:
        """Read the code for this run."""
        return code

    return execute


@task
def bedrock_check(effort: str | None = None) -> Task:
    code = secrets.token_hex(6)
    return Task(
        dataset=[Sample(input="Call read_code with an empty argument object {}. Reply with just the code it returns.",
                        target=code)],
        solver=react(tools=[read_code(code)], submit=False),
        scorer=match(location="exact", ignore_case=False),
        turn_limit=2,
        time_limit=60,
        config=GenerateConfig(max_tokens=512, reasoning_effort=effort, max_retries=0),
    )


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    add_model_options(parser)
    args = parser.parse_args()
    (log,) = eval(bedrock_check(reasoning_effort(args.model, args.reasoning_effort)), model=playground_model(args.model),
                  log_dir=str(LOG_DIR), display="plain")
    if log.status != "success" or not log.samples:
        raise SystemExit(f"Model check did not complete. See {log.location}")
    sample = log.samples[0]
    read = any(msg.role == "tool" and msg.function == "read_code" and not msg.error for msg in sample.messages)
    if not read or not sample.scores or sample.scores["match"].value != CORRECT:
        raise SystemExit(f"The agent did not return the code from its tool. See {log.location}")
    served = sorted({event.output.model for event in sample.events if event.event == "model"})
    if args.model.startswith(("openai/bedrock/", "openai-api/bedrock/")):
        model_id = args.model.split("/", 2)[2]
        if args.model.startswith("openai/bedrock/"):
            model_id = "openai." + model_id.removeprefix("openai.")
        if served != [model_id]:
            raise SystemExit(f"Requested {model_id} but Bedrock reported {served}. See {log.location}")
    usage = sample.model_usage.get(log.eval.model)
    if not usage or not usage.total_tokens:
        raise SystemExit(f"The provider returned no token counts. See {log.location}")
    print(f"Requested {log.eval.model}, served {', '.join(served)}, used {usage.total_tokens} tokens.")
    print(f"Transcript and score: {log.location}")


if __name__ == "__main__":
    main()
