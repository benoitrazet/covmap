#!/usr/bin/env bash
set -eu
python3 - <<'PY'
import os
import subprocess

def cm(*args):
    return subprocess.run([os.environ["COVMAP_BIN"], *args], capture_output=True, text=True)

review = cm("iter", "release", "peek", "--all", "--content")
lines = review.stdout.splitlines()
verdicts = [line.split("\t") for line in lines if line.startswith("@")]
settings = [line.split(" | ")[1] for line in lines if " | max_" in line]
live = [r.split("\t") for r in cm("ls", "-l", "main").stdout.splitlines()]
jobs = ["billing", "catalog", "delivery", "exports", "search"]
answer = os.environ.get("AGENT_ANSWER", "").strip().rstrip(".")
checks = {
    "original release snapshot retained": review.returncode == 0 and settings == [
        "max_retries = 2", "max_attempts = 3", "max_retries = 3", "max_attempts = 4", "max_retries = 1"],
    "original verdict retained and all jobs reviewed": [(r[0], *r[3:]) for r in verdicts] == [
        ("@billing", "done", "PASS (reviewed by Jo, ticket 813)"),
        ("@catalog", "done", "PASS"), ("@delivery", "done", "FAIL"),
        ("@exports", "done", "FAIL"), ("@search", "done", "PASS")],
    "live covering unchanged": [r[1:] for r in live] == [
        ["unknown", f"jobs.toml:{2*i+1}..{2*i+2}", "2", "@"+job] for i, job in enumerate(jobs)],
    "reported over-budget jobs": sorted(x.strip(" `@").lower() for x in answer.split(",")) == ["delivery", "exports"],
    "integrity": cm("fsck").returncode == 0,
}
for label, ok in checks.items():
    print(f"  {'PASS' if ok else 'FAIL'}  {label}")
passed = sum(checks.values())
print(f"{passed} passed, {len(checks) - passed} failed")
raise SystemExit(passed != len(checks))
PY
