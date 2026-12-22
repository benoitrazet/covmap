#!/usr/bin/env bash
set -euo pipefail
cm() { "$COVMAP_BIN" "$@" >/dev/null; }
cm init
cm cover
cm split main:jobs.toml 3 5 7 9
cm name main:jobs.toml:1 billing
cm name main:jobs.toml:3 catalog
cm name main:jobs.toml:5 delivery
cm name main:jobs.toml:7 exports
cm name main:jobs.toml:9 search
cm iter release new main --order file
cm iter release next
cm iter release done -m "PASS (reviewed by Jo, ticket 813)"
cm iter release next
cm iter release skip -m "Awaiting clarification of the budget."
cm iter release next

# Only the snapshot still describes the release candidate.
sed '4s/3/5/;6s/3/1/;8s/4/2/;10s/1/4/' jobs.toml > updated
mv updated jobs.toml
for job in catalog delivery exports search; do
  cm recut "main:@$job"
done
