#!/usr/bin/env bash
set -eu
python3 - <<'PY'
import os
import subprocess

def rows(repo, *args):
    result = subprocess.run([os.environ["COVMAP_BIN"], *args], cwd=repo, capture_output=True, text=True)
    return [line.split("\t") for line in result.stdout.splitlines()] if result.returncode == 0 else []

contracts = rows("contracts", "ls", "-l", "main")
sdk = rows("sdk", "ls", "-l", "main")
links = rows("contracts", "ls-links", "clients")
checks = {
    "each occurrence has its own name and exact boundaries": sorted((r[2], r[4]) for r in contracts) == [
        ("batch.md:1..2:25", "@batch-client"), ("batch.md:2:26..2", "@batch-retry"),
        ("web.md:1..2:27", "@web-client"), ("web.md:2:28..2", "@web-retry")],
    "SDK covering unchanged": [r[1:] for r in sdk] == [
        ["unknown", f"clients.py:{i}..{i}", "1", "@"+name]
        for i, name in enumerate(["web", "batch", "retry-worker", "retry-browser"], 1)],
    "each retry maps to its own function": sorted(r[:2] for r in links) == [
        ["@batch-client", "@batch"], ["@batch-retry", "@retry-worker"],
        ["@web-client", "@web"], ["@web-retry", "@retry-browser"]],
    "original documentation links retained": ["@batch-client", "@batch", "Background worker"] in links
        and ["@web-client", "@web", "Browser transport"] in links,
}
for repo in ("contracts", "sdk"):
    checks[f"{repo} integrity"] = subprocess.run([os.environ["COVMAP_BIN"], "fsck"], cwd=repo).returncode == 0
for label, ok in checks.items():
    print(f"  {'PASS' if ok else 'FAIL'}  {label}")
passed = sum(checks.values())
print(f"{passed} passed, {len(checks) - passed} failed")
raise SystemExit(passed != len(checks))
PY
