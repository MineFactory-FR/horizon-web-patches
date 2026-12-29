# MineFactory-FR/horizon-web-patches (LGPL-3.0-or-later Corresponding Source)

This repository publishes the complete **Corresponding Source** required by **GNU LGPL-3.0-or-later (§4(d))**
for the WebAssembly client binary (`horizon-client_bg.wasm`) distributed on `https://play.minefactory.fr`.

- **Upstream project**: [nobuildersnotools/horizon-web](https://github.com/nobuildersnotools/horizon-web) (branch `web`)
- **Pinned upstream commit**: `fa6cf5bea3e05e04cb47564cb4894162a5980e2a`
- **Minefactory source revision**: `3debbbdb4a4f`
- **Thematic patch series**: 7 patches in `ops/patches/`
- **Pinned build toolchain**:
  - Rust nightly: `nightly-2026-10-14` (`rust-src`, `wasm32-unknown-unknown`)
  - `wasm-bindgen-cli`: `0.2.130`
  - `binaryen` (`wasm-opt`): `version_134.a`
- **License**: All Horizon modifications in `ops/patches/` are licensed under **LGPL-3.0-or-later**
  (see verbatim `LICENSE` and `COPYING` in this repository, or <https://www.gnu.org/licenses/lgpl-3.0.txt>).
  Original Minefactory crates (`baf2-proto`, `baf2-server`, `baf2-ui`) and default skins (`packs/skins/default/`)
  are MIT-licensed.

## Reproducible Build & Relink Instructions

```bash
# 1. Clone upstream horizon-web at pinned commit fa6cf5bea3e05e04cb47564cb4894162a5980e2a and apply ops/patches/*.patch
./ops/bootstrap_horizon.sh

# 2. Sync native Minefactory crates into horizon/crates/horizon-baf2-*
./ops/sync_crates.sh --sync

# 3. Build and relink the WebGPU/WASM client (Tier 1 + Tier 2)
cd horizon && PROFILE=release BUNDLE=0 DIST=../dist/web/engine ./web/build.sh
python3 ../ops/check_wasm_tables.py ../dist/web/engine/pkg/horizon-client_bg.wasm
```
