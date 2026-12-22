#!/usr/bin/env bash
set -euo pipefail
cm() { "$COVMAP_BIN" "$@" >/dev/null; }
(
  cd sdk
  cm init
  cm cover
  cm split main:clients.py 2 3 4
  cm name main:clients.py:1 web
  cm name main:clients.py:2 batch
  cm name main:clients.py:3 retry-worker
  cm name main:clients.py:4 retry-browser
)
cd contracts
cm init
cm cover
cm name main:web.md:1 web-client
cm name main:batch.md:1 batch-client
cm peer bind sdk ../sdk
cm connect main sdk:main clients
cm link clients @web-client @web -m "Browser transport"
cm link clients @batch-client @batch -m "Background worker"
