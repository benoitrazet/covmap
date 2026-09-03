#!/usr/bin/env bash
set -euo pipefail

( cd spec && "$COVMAP_BIN" init && "$COVMAP_BIN" cover ) >/dev/null
( cd impl && "$COVMAP_BIN" init && "$COVMAP_BIN" cover ) >/dev/null

( cd spec && "$COVMAP_BIN" split main:api.md 3 7 11 ) >/dev/null
( cd spec && "$COVMAP_BIN" label main:api.md:1 preamble ) >/dev/null
( cd spec && "$COVMAP_BIN" label main:api.md:3 mapped ) >/dev/null
( cd spec && "$COVMAP_BIN" label main:api.md:7 mapped ) >/dev/null
( cd spec && "$COVMAP_BIN" label main:api.md:11 mapped ) >/dev/null
( cd spec && "$COVMAP_BIN" name main:api.md:3 list-widgets ) >/dev/null
( cd spec && "$COVMAP_BIN" name main:api.md:7 create-widget ) >/dev/null
( cd spec && "$COVMAP_BIN" name main:api.md:11 delete-widget ) >/dev/null

( cd impl && "$COVMAP_BIN" split main:routes.rs 6 11 ) >/dev/null
( cd impl && "$COVMAP_BIN" label main:routes.rs:1 mapped ) >/dev/null
( cd impl && "$COVMAP_BIN" label main:routes.rs:6 mapped ) >/dev/null
( cd impl && "$COVMAP_BIN" label main:routes.rs:11 mapped ) >/dev/null
( cd impl && "$COVMAP_BIN" name main:routes.rs:1 list-handler ) >/dev/null
( cd impl && "$COVMAP_BIN" name main:routes.rs:6 create-handler ) >/dev/null
( cd impl && "$COVMAP_BIN" name main:routes.rs:11 delete-handler ) >/dev/null

( cd spec && "$COVMAP_BIN" peer bind handlers ../impl ) >/dev/null
( cd spec && "$COVMAP_BIN" connect main handlers:main routes ) >/dev/null
( cd spec && "$COVMAP_BIN" link routes @list-widgets @list-handler \
    -m "The list contract maps to the session-protected list handler." ) >/dev/null
( cd spec && "$COVMAP_BIN" link routes @create-widget @create-handler \
    -m "The editor requirement maps to the handler's editor-role guard." ) >/dev/null
( cd spec && "$COVMAP_BIN" link routes @delete-widget @delete-handler \
    -m "The administrator requirement maps to the handler's administrator-role guard." ) >/dev/null

echo "Setup done. Connection 'routes' has three resolved links with rationale."
echo "Review each mapping claim through a connection iterator."
