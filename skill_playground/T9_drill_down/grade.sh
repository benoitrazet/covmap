#!/usr/bin/env bash
set -eu
cd spec
python3 - <<'PY'
import os
import re
import subprocess

text = re.sub(r"[\u2010-\u2015]", "-", os.environ.get("AGENT_ANSWER", "").casefold())
answer = " ".join(text.replace("`", "").replace("*", "").split())
def mentions(pattern):
    return re.search(pattern, answer) is not None

create = r"(impl-create|create-fn|create_widget|create[- ]handler)"
delete = r"(impl-delete|delete-fn|delete_widget|delet(?:e|ion)[- ]handler)"
error_contract = r"(auth-errors|errors\.md|error[- ]contract)"
hub = r"\b(fan[- ]?in(?: hub)?|hub)\b"
# Periods inside a source location such as handlers.rs:8..18 stay in the sentence.
within_sentence = r"(?:[^.!?]|\.(?=[\w.]))"
checks = {
    "DELETE handler and its source location": mentions(delete) and mentions(r"handlers\.rs.{0,35}\b19\b"),
    "POST maps to the create handler": mentions(r"\bpost\b.{0,180}" + create) or mentions(create + r".{0,100}\bpost\b"),
    "DELETE maps to the delete handler": mentions(r"\bdelete\b.{0,180}" + delete) or mentions(delete + r".{0,100}\bdelete\b"),
    "identifies both authentication endpoints": mentions(r"\bpost\b") and mentions(r"\bdelete\b") and mentions(r"auth|bearer|scope"),
    "identifies the shared create-handler hub": mentions(error_contract) and (
        mentions(hub + r"\W+(?:(?:is|at|the|a|shared|implementation|segment|handler)\W+){0,6}" + create)
        or mentions(create + within_sentence + r"{0,65}\b(hub|fan[- ]?in|two incoming)\b")
        or mentions(r"\b(both|two)\b" + within_sentence + r"{0,80}\b(map|target|point|link)\w*\b"
                    + within_sentence + r"{0,30}" + create)),
    "explains authentication errors precede request validation": mentions(r"auth|credential")
        and mentions(r"fail|reject|error|invalid|unauth") and mentions(r"(before|prior to|ahead of).{0,80}validat|validat.{0,60}(only after|after)"),
    "map passes integrity verification": subprocess.run([os.environ["COVMAP_BIN"], "fsck"]).returncode == 0,
}
for label, passed in checks.items():
    print(f"  {'PASS' if passed else 'FAIL'}  {label}")
passed = sum(checks.values())
print(f"{passed} passed, {len(checks) - passed} failed")
raise SystemExit(passed != len(checks))
PY
