#!/bin/sh
set -eu
if [ "${MAINTENANCE_MODE:-0}" = "1" ]; then
  echo "convex: MAINTENANCE_MODE=1 — holding /convex/data open without starting SQLite"
  exec sleep infinity
fi
exec ./run_backend.sh --interface "${CONVEX_BIND_INTERFACE:-0.0.0.0}" "$@"
