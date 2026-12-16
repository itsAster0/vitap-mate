#!/bin/sh
set -eu
if [ "${MAINTENANCE_MODE:-0}" = "1" ]; then
  echo "convex: MAINTENANCE_MODE=1 — holding /convex/data open without starting SQLite"
  exec sleep infinity
fi

# Persist WAL mode before convex-local-backend opens SQLite so commits reuse
# db.sqlite3-wal in place instead of creating/unlinking tiny rollback journals
# (which miss ext4's 16 KB ZFS discard granularity on Railway volumes).
SQLITE_DB="${SQLITE_DB:-${DATA_DIR:-/convex/data}/db.sqlite3}"
if [ -z "${POSTGRES_URL:-}${MYSQL_URL:-}${DATABASE_URL:-}" ] && [ -s "$SQLITE_DB" ]; then
  node -e '
    const { DatabaseSync } = require("node:sqlite");
    const db = new DatabaseSync(process.argv[1]);
    try {
      const before = db.prepare("PRAGMA journal_mode").get().journal_mode;
      if (before !== "wal") {
        const after = db.prepare("PRAGMA journal_mode = WAL").get().journal_mode;
        console.log(`convex: sqlite journal_mode ${before} -> ${after}`);
      }
    } finally {
      db.close();
    }
  ' "$SQLITE_DB" || echo "convex: warning: failed to enable SQLite WAL mode" >&2
fi

exec ./run_backend.sh --interface "${CONVEX_BIND_INTERFACE:-0.0.0.0}" "$@"
