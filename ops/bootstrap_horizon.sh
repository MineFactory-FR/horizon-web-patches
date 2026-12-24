#!/usr/bin/env bash
# Reproducible bootstrap of the pinned `nobuildersnotools/horizon-web` upstream fork + thematic patch series + BAF2 crates.
# Ensures LGPL-3.0-or-later build reproducibility for invited contributors and CI runners.
# When `HORIZON_CACHE_DIR` is set (e.g. persistent self-hosted runner NVMe), reuses the exact
# pinned+patched tree as long as `PINNED_SHA` + `ops/patches/*.patch` SHA-256 match,
# preserving file mtimes so Cargo incremental / target caches stay 100% warm.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

UPSTREAM_URL="${HORIZON_UPSTREAM_URL:-https://github.com/nobuildersnotools/horizon-web.git}"
PINNED_SHA="fa6cf5bea3e05e04cb47564cb4894162a5980e2a"
PATCH_SHA="$(python3 "$ROOT/ops/horizon_patches.py" hash)"
DESIRED_STAMP="${PINNED_SHA}:${PATCH_SHA}"

bootstrap_dir() {
  local target_dir="$1"
  local stamp_file="${target_dir}/.horizon-bootstrap.stamp"

  if [ -d "${target_dir}/.git" ] && [ -f "${stamp_file}" ] && [ "$(cat "${stamp_file}")" = "${DESIRED_STAMP}" ]; then
    echo "[bootstrap-horizon] Cached tree at ${target_dir} matches ${PINNED_SHA:0:10} + patch ${PATCH_SHA:0:10} (0s fast path, mtimes preserved)."
    return 0
  fi

  if [ -d "${target_dir}/.git" ]; then
    echo "[bootstrap-horizon] Existing checkout at ${target_dir} ($(git -C "$target_dir" rev-parse --short HEAD 2>/dev/null || echo unknown))."
    # If cached checkout exists but patch changed, cleanly reset to pinned SHA before re-applying patch
    if [ -n "${HORIZON_CACHE_DIR:-}" ] && [ "$target_dir" = "$HORIZON_CACHE_DIR" ]; then
      git -C "$target_dir" reset --hard -q "$PINNED_SHA" 2>/dev/null || {
        rm -rf "$target_dir"
      }
      if [ -d "${target_dir}/.git" ]; then
        git -C "$target_dir" clean -fdq -e target
      fi
    fi
  fi

  if [ ! -d "${target_dir}/.git" ]; then
    echo "[bootstrap-horizon] Fetching exact pinned commit ${PINNED_SHA} from ${UPSTREAM_URL}..."
    mkdir -p "$target_dir"
    git -C "$target_dir" init -q
    git -C "$target_dir" remote add origin "$UPSTREAM_URL"
    if git -C "$target_dir" fetch --depth 1 origin "$PINNED_SHA" 2>/dev/null; then
      git -C "$target_dir" checkout -q FETCH_HEAD
    else
      echo "[bootstrap-horizon] Direct commit fetch unsupported; cloning branch web and checking out ${PINNED_SHA}..."
      rm -rf "$target_dir"
      git clone --branch web --single-branch "$UPSTREAM_URL" "$target_dir"
      git -C "$target_dir" checkout -q "$PINNED_SHA"
    fi
  fi

  if git -C "$target_dir" diff --quiet; then
    echo "[bootstrap-horizon] Applying thematic patch series ops/patches/*.patch..."
    python3 "$ROOT/ops/horizon_patches.py" apply "$target_dir"
    printf '%s\n' "$DESIRED_STAMP" > "$stamp_file"
  else
    echo "[bootstrap-horizon] ${target_dir} already has local modifications; skipping patch apply."
  fi
}

if [ -n "${HORIZON_CACHE_DIR:-}" ]; then
  bootstrap_dir "$HORIZON_CACHE_DIR"
  if [ -L "$ROOT/horizon" ]; then
    ln -sfn "$HORIZON_CACHE_DIR" "$ROOT/horizon"
  elif [ ! -e "$ROOT/horizon" ]; then
    ln -s "$HORIZON_CACHE_DIR" "$ROOT/horizon"
  else
    bootstrap_dir "$ROOT/horizon"
  fi
else
  bootstrap_dir "$ROOT/horizon"
fi

"$ROOT/ops/sync_crates.sh" --sync
echo "[bootstrap-horizon] Ready. Build server via: cargo build --manifest-path horizon/Cargo.toml --profile fast -p horizon-baf2-server"
