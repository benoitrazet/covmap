#!/usr/bin/env bash
set -euo pipefail

"$COVMAP_BIN" init >/dev/null
printf '/guide.md\n' > .covmap/include
"$COVMAP_BIN" cover main >/dev/null

mkdir -p .covmap/selections/retire
printf '/guide.md\n' > .covmap/selections/retire/include
"$COVMAP_BIN" cover retire >/dev/null

"$COVMAP_BIN" iter retire_review new retire >/dev/null
"$COVMAP_BIN" connect retire main retire_map >/dev/null
