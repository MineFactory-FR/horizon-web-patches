#!/usr/bin/env python3
"""Thematic patch-series manager for the pinned Horizon upstream fork (ADR-0017 / LGPL-3.0-or-later).

Replaces the monolithic 350 KiB `ops/horizon-web-factory.patch` with ordered,
non-overlapping thematic patches under `ops/patches/NN-<domain>.patch` so
multi-dev / multi-agent edits across distinct Horizon subsystems never collide.

Commands:
    python3 ops/horizon_patches.py list
    python3 ops/horizon_patches.py check
    python3 ops/horizon_patches.py hash
    python3 ops/horizon_patches.py apply <horizon_dir>
    python3 ops/horizon_patches.py split-legacy <legacy_patch_file>
    python3 ops/horizon_patches.py export [--horizon horizon]
    python3 ops/horizon_patches.py classify-diff <old_ref> [new_ref] [--json]

Standard library only (Python 3.9+).
"""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import subprocess
import sys
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parent.parent
PATCH_DIR = ROOT / "ops" / "patches"
LEGACY_PATCH = "ops/horizon-web-factory.patch"
PATCH_NAME_RE = re.compile(r"^\d{2}-[a-z0-9]+(?:-[a-z0-9]+)*\.patch$")

# Deterministic routing from inner Horizon target path -> thematic patch filename.
# Order matters: first matching regex wins. Every target maps to exactly one patch.
THEMATIC_BUCKETS: list[tuple[str, re.Pattern[str]]] = [
    (
        "01-workspace-and-deps.patch",
        re.compile(r"^(Cargo\.toml|Cargo\.lock)$"),
    ),
    (
        "02-web-shell-and-build.patch",
        re.compile(r"^web/"),
    ),
    (
        "03-os-input-assets-and-narrator.patch",
        re.compile(r"^crates/(horizon-os|horizon-client-input|horizon-narrator|horizon-assets)/"),
    ),
    (
        "04-client-render-sky-and-options.patch",
        re.compile(r"^crates/horizon-client-render/"),
    ),
    (
        "05-client-ui-title-auth-and-lang.patch",
        re.compile(
            r"^crates/horizon-client/("
            r"assets/|"
            r"src/title(\.rs|/)|"
            r"src/game/interface/|"
            r"src/(win_screen|reconnect|advancements)\.rs$"
            r")"
        ),
    ),
    (
        "07-server-lan-void-and-game.patch",
        re.compile(
            r"^("
            r"crates/horizon-game/|"
            r"crates/horizon-client/src/lan/|"
            r"crates/horizon-client/src/flatgen\.rs$"
            r")"
        ),
    ),
    (
        "06-client-runtime-network-and-modding.patch",
        re.compile(r"^crates/horizon-client/"),
    ),
]

FALLBACK_BUCKET = "06-client-runtime-network-and-modding.patch"

# Inner Horizon paths guaranteed to affect ONLY the web/WASM client (never `horizon-baf2-server`).
# Any unrecognized or shared target is fail-safe treated as affecting BOTH wasm and server.
CLIENT_ONLY_TARGET_RE = re.compile(
    r"^("
    r"web/|"
    r"crates/horizon-client-render/|"
    r"crates/horizon-client-input/|"
    r"crates/horizon-narrator/|"
    r"crates/horizon-os/src/(web|net)\.rs$|"
    r"crates/horizon-client/assets/horizon/lang/|"
    r"crates/horizon-client/src/title(\.rs|/)|"
    r"crates/horizon-client/src/game/interface/(auth_screen|issue_report_screen|skin_screen|startup_menu|render_settings|perspective|play_keys|screens|pointer_capture|ime|shader_packs|debug_options|render_tick)\.rs$|"
    r"crates/horizon-client/src/game/interface/(extras|pad_menu)/|"
    r"crates/horizon-client/src/game/runtime/(loading_screen|window_handler|event_loop|resource_loader|resource_tables)\.rs$"
    r")"
)


def is_horizon_patch_path(rel_path: str) -> bool:
    norm = rel_path.strip()
    return norm == LEGACY_PATCH or (norm.startswith("ops/patches/") and norm.endswith(".patch"))


def route_target(inner_path: str) -> str:
    for bucket, rx in THEMATIC_BUCKETS:
        if rx.search(inner_path):
            return bucket
    return FALLBACK_BUCKET


def split_unified_sections(raw: str) -> dict[str, str]:
    """Split a unified `git diff` string into an ordered mapping {target_path: raw_section}."""
    sections: dict[str, str] = {}
    cur: str | None = None
    buf: list[str] = []
    for ln in raw.splitlines(keepends=True):
        m = re.match(r"^diff --git a/(.+?) b/(.+?)\r?\n?$", ln)
        if m:
            if cur is not None:
                sections[cur] = "".join(buf)
            cur = m.group(2)
            buf = [ln]
        elif cur is not None:
            buf.append(ln)
    if cur is not None:
        sections[cur] = "".join(buf)
    return sections


def list_patch_files(patch_dir: Path = PATCH_DIR) -> list[Path]:
    if not patch_dir.is_dir():
        return []
    return sorted(p for p in patch_dir.iterdir() if p.is_file() and p.suffix == ".patch")


def load_combined_sections(patch_dir: Path = PATCH_DIR, legacy_path: Path | None = None) -> dict[str, str]:
    """Load all unified diff sections from `ops/patches/*.patch` (falling back to legacy patch if absent)."""
    files = list_patch_files(patch_dir)
    if files:
        combined: dict[str, str] = {}
        for p in files:
            secs = split_unified_sections(p.read_text(encoding="utf-8", errors="replace"))
            combined.update(secs)
        return combined
    leg = legacy_path or (ROOT / LEGACY_PATCH)
    if leg.is_file():
        return split_unified_sections(leg.read_text(encoding="utf-8", errors="replace"))
    return {}


def load_combined_sections_at_ref(repo_root: Path, git_ref: str) -> dict[str, str]:
    """Read combined Horizon patch sections from a git commit/ref (works for both legacy & split series)."""
    tree_proc = subprocess.run(
        ["git", "-C", str(repo_root), "ls-tree", "-r", "--name-only", git_ref, "ops/patches"],
        capture_output=True,
        text=True,
        check=False,
    )
    patch_paths = sorted(
        p.strip()
        for p in (tree_proc.stdout if tree_proc.returncode == 0 else "").splitlines()
        if p.strip().endswith(".patch")
    )
    if patch_paths:
        combined: dict[str, str] = {}
        for rel in patch_paths:
            show = subprocess.run(
                ["git", "-C", str(repo_root), "show", f"{git_ref}:{rel}"],
                capture_output=True,
                text=True,
                check=False,
            )
            if show.returncode == 0:
                combined.update(split_unified_sections(show.stdout))
        return combined

    legacy_show = subprocess.run(
        ["git", "-C", str(repo_root), "show", f"{git_ref}:{LEGACY_PATCH}"],
        capture_output=True,
        text=True,
        check=False,
    )
    if legacy_show.returncode == 0:
        return split_unified_sections(legacy_show.stdout)
    return {}


def compute_series_sha256(patch_dir: Path = PATCH_DIR) -> str:
    files = list_patch_files(patch_dir)
    if not files:
        raise RuntimeError(f"No patch files found in {patch_dir}")
    h = hashlib.sha256()
    for p in files:
        h.update(p.name.encode("utf-8"))
        h.update(b"\0")
        h.update(p.read_bytes())
        h.update(b"\0")
    return h.hexdigest()


def validate_series(patch_dir: Path = PATCH_DIR) -> tuple[list[str], dict[str, list[str]]]:
    """Validate `ops/patches/*.patch` naming, non-emptiness, target routing and zero overlaps."""
    errors: list[str] = []
    by_patch: dict[str, list[str]] = {}
    seen_targets: dict[str, str] = {}

    files = list_patch_files(patch_dir)
    if not files:
        return [f"No .patch files found in {patch_dir}"], by_patch

    for p in files:
        if not PATCH_NAME_RE.match(p.name):
            errors.append(f"{p.name}: filename must match NN-slug.patch (e.g. 01-workspace-and-deps.patch)")
        raw = p.read_text(encoding="utf-8", errors="replace")
        if not raw.strip():
            errors.append(f"{p.name}: patch file is empty")
            continue
        secs = split_unified_sections(raw)
        if not secs:
            errors.append(f"{p.name}: contains no `diff --git` sections")
            continue
        targets = sorted(secs.keys())
        by_patch[p.name] = targets
        for tgt in targets:
            if tgt in seen_targets:
                errors.append(f"Duplicate patch target {tgt!r} in both {seen_targets[tgt]} and {p.name}")
            else:
                seen_targets[tgt] = p.name

    return errors, by_patch


def classify_patch_delta(
    old_sections: dict[str, str],
    new_sections: dict[str, str],
) -> dict[str, Any]:
    changed_targets = sorted(
        t for t in (set(old_sections) | set(new_sections)) if old_sections.get(t) != new_sections.get(t)
    )
    if not changed_targets:
        return {
            "changed_targets": [],
            "server_targets": [],
            "client_only_targets": [],
            "patch_wasm": False,
            "patch_server": False,
        }
    server_targets = [t for t in changed_targets if not CLIENT_ONLY_TARGET_RE.search(t)]
    client_only_targets = [t for t in changed_targets if CLIENT_ONLY_TARGET_RE.search(t)]
    return {
        "changed_targets": changed_targets,
        "server_targets": server_targets,
        "client_only_targets": client_only_targets,
        "patch_wasm": True,
        "patch_server": bool(server_targets),
    }


def write_thematic_series(sections: dict[str, str], patch_dir: Path = PATCH_DIR) -> dict[str, list[str]]:
    patch_dir.mkdir(parents=True, exist_ok=True)
    grouped: dict[str, list[tuple[str, str]]] = {}
    for target, raw_sec in sections.items():
        bucket = route_target(target)
        grouped.setdefault(bucket, []).append((target, raw_sec))

    # Remove stale managed patch files no longer produced
    for existing in list_patch_files(patch_dir):
        if existing.name not in grouped:
            existing.unlink()

    summary: dict[str, list[str]] = {}
    for bucket in sorted(grouped.keys()):
        items = sorted(grouped[bucket], key=lambda pair: pair[0])
        out_chunks: list[str] = []
        for _, chunk in items:
            out_chunks.append(chunk if chunk.endswith("\n") else chunk + "\n")
        (patch_dir / bucket).write_text("".join(out_chunks), encoding="utf-8")
        summary[bucket] = [t for t, _ in items]
    return summary


def export_from_horizon_checkout(horizon_dir: Path, patch_dir: Path = PATCH_DIR) -> dict[str, list[str]]:
    """Export all tracked modifications AND new untracked files (excluding synced baf2 crates/caches) to ops/patches/."""
    if not (horizon_dir / ".git").exists():
        raise RuntimeError(f"{horizon_dir} is not a git checkout")

    diff_proc = subprocess.run(
        ["git", "-C", str(horizon_dir), "diff", "--binary"],
        capture_output=True,
        text=True,
        check=True,
    )
    sections = split_unified_sections(diff_proc.stdout)

    # Also capture new untracked files that belong to the Horizon patch (excluding synced baf2 crates, target/, stamps)
    untracked_proc = subprocess.run(
        ["git", "-C", str(horizon_dir), "ls-files", "--others", "--exclude-standard"],
        capture_output=True,
        text=True,
        check=True,
    )
    skip_prefixes = (
        "crates/horizon-baf2-proto/",
        "crates/horizon-baf2-server/",
        "crates/horizon-baf2-ui/",
        "target/",
        ".horizon-bootstrap.stamp",
    )
    for rel in sorted(untracked_proc.stdout.splitlines()):
        rel = rel.strip()
        if not rel or rel.startswith(skip_prefixes):
            continue
        nd = subprocess.run(
            ["git", "-C", str(horizon_dir), "diff", "--no-index", "--binary", "/dev/null", rel],
            capture_output=True,
            text=True,
            check=False,
        )
        # git diff --no-index returns 1 when differences exist
        if nd.returncode in (0, 1) and nd.stdout.strip():
            fixed = nd.stdout.replace(f"diff --git a/dev/null b/{rel}", f"diff --git a/{rel} b/{rel}", 1)
            fixed = fixed.replace("--- a/dev/null\n", "--- /dev/null\n", 1)
            sections.update(split_unified_sections(fixed))

    return write_thematic_series(sections, patch_dir=patch_dir)


def cmd_list() -> int:
    errors, by_patch = validate_series()
    if errors:
        for e in errors:
            print(f"ERROR: {e}", file=sys.stderr)
        return 1
    total = sum(len(v) for v in by_patch.values())
    print(f"Horizon thematic patch series ({len(by_patch)} patches, {total} target files):")
    for name, targets in by_patch.items():
        size_kb = (PATCH_DIR / name).stat().st_size / 1024.0
        print(f"  - {name} ({len(targets)} files, {size_kb:.1f} KiB)")
        for t in targets:
            print(f"      {t}")
    return 0


def cmd_check() -> int:
    errors, by_patch = validate_series()
    if errors:
        print("FAIL: Horizon patch series check failed:", file=sys.stderr)
        for e in errors:
            print(f"  - {e}", file=sys.stderr)
        return 1
    total = sum(len(v) for v in by_patch.values())
    sha = compute_series_sha256()[:12]
    print(f"[horizon-patches] PASS — {len(by_patch)} thematic patches, {total} unique targets, sha256={sha}")
    return 0


def cmd_hash() -> int:
    print(compute_series_sha256())
    return 0


def cmd_apply(target_dir: Path) -> int:
    errors, by_patch = validate_series()
    if errors:
        for e in errors:
            print(f"ERROR: {e}", file=sys.stderr)
        return 1
    files = list_patch_files()
    for p in files:
        chk = subprocess.run(
            ["git", "-C", str(target_dir), "apply", "--check", str(p)],
            capture_output=True,
            text=True,
            check=False,
        )
        if chk.returncode != 0:
            print(f"ERROR: git apply --check failed for {p.name}:\n{chk.stderr}", file=sys.stderr)
            return chk.returncode
    for p in files:
        app = subprocess.run(
            ["git", "-C", str(target_dir), "apply", str(p)],
            capture_output=True,
            text=True,
            check=False,
        )
        if app.returncode != 0:
            print(f"ERROR: git apply failed for {p.name}:\n{app.stderr}", file=sys.stderr)
            return app.returncode
    print(f"[horizon-patches] Applied {len(files)} thematic patches ({sum(len(v) for v in by_patch.values())} files) cleanly.")
    return 0


def cmd_split_legacy(legacy_file: Path) -> int:
    raw = legacy_file.read_text(encoding="utf-8", errors="replace")
    sections = split_unified_sections(raw)
    summary = write_thematic_series(sections)
    print(f"[horizon-patches] Split {legacy_file} ({len(sections)} files) into {len(summary)} thematic patches:")
    for name, targets in summary.items():
        print(f"  - ops/patches/{name}: {len(targets)} files")
    return 0


def cmd_export(horizon_dir: Path) -> int:
    summary = export_from_horizon_checkout(horizon_dir)
    total = sum(len(v) for v in summary.values())
    print(f"[horizon-patches] Exported {total} files into {len(summary)} thematic patches in ops/patches/:")
    for name, targets in summary.items():
        print(f"  - ops/patches/{name}: {len(targets)} files")
    return 0


def cmd_classify_diff(old_ref: str, new_ref: str | None, as_json: bool) -> int:
    old_sec = load_combined_sections_at_ref(ROOT, old_ref)
    new_sec = load_combined_sections_at_ref(ROOT, new_ref) if new_ref else load_combined_sections()
    result = classify_patch_delta(old_sec, new_sec)
    if as_json:
        print(json.dumps(result, indent=2, sort_keys=True))
    else:
        print(
            f"changed={len(result['changed_targets'])} wasm={result['patch_wasm']} "
            f"server={result['patch_server']} server_targets={result['server_targets'][:10]}"
        )
    return 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = parser.add_subparsers(dest="cmd", required=True)
    sub.add_parser("list")
    sub.add_parser("check")
    sub.add_parser("hash")
    p_apply = sub.add_parser("apply")
    p_apply.add_argument("target_dir", type=Path)
    p_split = sub.add_parser("split-legacy")
    p_split.add_argument("legacy_file", type=Path)
    p_export = sub.add_parser("export")
    p_export.add_argument("--horizon", type=Path, default=ROOT / "horizon")
    p_cls = sub.add_parser("classify-diff")
    p_cls.add_argument("old_ref")
    p_cls.add_argument("new_ref", nargs="?", default=None)
    p_cls.add_argument("--json", action="store_true")

    args = parser.parse_args(argv)
    if args.cmd == "list":
        return cmd_list()
    if args.cmd == "check":
        return cmd_check()
    if args.cmd == "hash":
        return cmd_hash()
    if args.cmd == "apply":
        return cmd_apply(args.target_dir.resolve())
    if args.cmd == "split-legacy":
        return cmd_split_legacy(args.legacy_file.resolve())
    if args.cmd == "export":
        return cmd_export(args.horizon.resolve())
    return cmd_classify_diff(args.old_ref, args.new_ref, args.json)


if __name__ == "__main__":
    raise SystemExit(main())
