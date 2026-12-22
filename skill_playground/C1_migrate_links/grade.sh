#!/usr/bin/env bash
set -eu
python3 - <<'PY'
import os
import subprocess

def rows(repo, *args):
    result = subprocess.run([os.environ["COVMAP_BIN"], *args], cwd=repo, capture_output=True, text=True)
    return [line.split("\t") for line in result.stdout.splitlines()] if result.returncode == 0 else []

def names(repo):
    return [(r[2], r[4]) for r in rows(repo, "ls", "-l", "main")]

checks = {
    "contract names and boundaries": names("spec") == [
        ("orders.md:1..1", "@submit-order"), ("orders.md:2..2", "@replace"), ("orders.md:3..3", "@resend")],
    "worker names and boundaries": names("worker") == [
        ("jobs.py:1..1", "@notify"), ("jobs.py:2..2", "@hold-stock")],
    "all four named pairs and exact notes": sorted(rows("spec", "ls-links", "fulfillment")) == [
        ["@replace", "@hold-stock", "Reserve a second shipment."],
        ["@resend", "@notify", "Reuse the original receipt."],
        ["@submit-order", "@hold-stock", r"Hold stock before charging.\n\nSee checkout case 41."],
        ["@submit-order", "@notify", "Send the initial receipt."]],
}
for repo in ("spec", "worker"):
    checks[f"{repo} integrity"] = subprocess.run([os.environ["COVMAP_BIN"], "fsck"], cwd=repo).returncode == 0
for label, ok in checks.items():
    print(f"  {'PASS' if ok else 'FAIL'}  {label}")
passed = sum(checks.values())
print(f"{passed} passed, {len(checks) - passed} failed")
raise SystemExit(passed != len(checks))
PY
