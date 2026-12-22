#!/usr/bin/env bash
set -euo pipefail
cm() { "$COVMAP_BIN" "$@" >/dev/null; }
(
  cd worker
  cm init
  cm cover
  cm split main:jobs.py 2
  cm name main:jobs.py:1 notify
  cm name main:jobs.py:2 reserve
)
cd spec
cm init
cm cover
cm split main:orders.md 2 3
cm name main:orders.md:1 place-order
cm name main:orders.md:2 replace
cm name main:orders.md:3 resend
cm peer bind jobs ../worker
cm connect main jobs:main fulfillment
cm link fulfillment @place-order @reserve -m "Hold stock before charging." -m "See checkout case 41."
cm link fulfillment @place-order @notify -m "Send the initial receipt."
cm link fulfillment @replace @reserve -m "Reserve a second shipment."
cm link fulfillment @resend @notify -m "Reuse the original receipt."
