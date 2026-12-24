#!/usr/bin/env bash
# Single Source of Truth crate mirror & parity guard between root `baf2-*` and `horizon/crates/horizon-baf2-*`.
# Usage:
#   ./ops/sync_crates.sh          # Sync root baf2-{proto,server,ui}/{src,Cargo.toml,build.rs} -> horizon/crates/horizon-baf2-*
#   ./ops/sync_crates.sh --check  # Fail non-zero if any drift exists (when horizon/ checkout is present)
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

MODE="${1:---sync}"
CRATES=(proto server ui)

if [ ! -d "$ROOT/horizon/crates" ]; then
  if [ "$MODE" = "--check" ]; then
    echo "[sync-crates] horizon/ checkout absent (CI lite mode) — skipping mirror parity check."
    exit 0
  fi
  echo "ERROR: horizon/ checkout not found. Run ./ops/bootstrap_horizon.sh first." >&2
  exit 1
fi

case "$MODE" in
  --sync)
    for c in "${CRATES[@]}"; do
      mkdir -p "horizon/crates/horizon-baf2-${c}/src"
      rsync -rc --delete "baf2-${c}/src/" "horizon/crates/horizon-baf2-${c}/src/"
      cmp -s "baf2-${c}/Cargo.toml" "horizon/crates/horizon-baf2-${c}/Cargo.toml" 2>/dev/null \
        || cp -f "baf2-${c}/Cargo.toml" "horizon/crates/horizon-baf2-${c}/Cargo.toml"
      if [ -f "baf2-${c}/build.rs" ]; then
        cmp -s "baf2-${c}/build.rs" "horizon/crates/horizon-baf2-${c}/build.rs" 2>/dev/null \
          || cp -f "baf2-${c}/build.rs" "horizon/crates/horizon-baf2-${c}/build.rs"
      fi
    done
    echo "[sync-crates] Synced baf2-{proto,server,ui} -> horizon/crates/horizon-baf2-*"
    ;;
  --check)
    drift=0
    for c in "${CRATES[@]}"; do
      if ! diff -rq "baf2-${c}/src" "horizon/crates/horizon-baf2-${c}/src" >/dev/null 2>&1; then
        echo "DRIFT detected in baf2-${c}/src vs horizon/crates/horizon-baf2-${c}/src" >&2
        diff -rq "baf2-${c}/src" "horizon/crates/horizon-baf2-${c}/src" >&2 || true
        drift=1
      fi
      if ! cmp -s "baf2-${c}/Cargo.toml" "horizon/crates/horizon-baf2-${c}/Cargo.toml" 2>/dev/null; then
        echo "DRIFT detected in baf2-${c}/Cargo.toml vs horizon/crates/horizon-baf2-${c}/Cargo.toml" >&2
        drift=1
      fi
      if [ -f "baf2-${c}/build.rs" ] || [ -f "horizon/crates/horizon-baf2-${c}/build.rs" ]; then
        if ! cmp -s "baf2-${c}/build.rs" "horizon/crates/horizon-baf2-${c}/build.rs" 2>/dev/null; then
          echo "DRIFT detected in baf2-${c}/build.rs vs horizon/crates/horizon-baf2-${c}/build.rs" >&2
          drift=1
        fi
      fi
    done
    if [ "$drift" -ne 0 ]; then
      echo "Run ./ops/sync_crates.sh to reconcile crate mirrors." >&2
      exit 1
    fi
    echo "[sync-crates] PASS — 100% parity across baf2-{proto,server,ui} (src + Cargo.toml + build.rs)"
    ;;
  *)
    echo "Usage: $0 [--sync|--check]" >&2
    exit 1
    ;;
esac
