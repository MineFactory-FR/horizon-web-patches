# MineFactory-FR/horizon-web-patches (LGPL-3.0-or-later Corresponding Source)

This repository publishes the complete **Corresponding Source** required by **GNU LGPL-3.0-or-later (§4(d))**
for the WebAssembly client binary (`horizon-client_bg.wasm`) distributed on `https://play.minefactory.fr`.

- **Upstream project**: [nobuildersnotools/horizon-web](https://github.com/nobuildersnotools/horizon-web) (branch `web`)
- **Pinned upstream commit**: `fa6cf5b`
- **Minefactory source revision**: `0e6ff25300cf`
- **Thematic patch series**: 7 patches in `ops/patches/`
- **License**: All Horizon modifications in `ops/patches/` are licensed under **LGPL-3.0-or-later**
  (full license text: <https://www.gnu.org/licenses/lgpl-3.0.txt>). Original Minefactory crates
  (`baf2-proto`, `baf2-server`, `baf2-ui`) are MIT-licensed.

## Reproducible Build & Relink Instructions

```bash
# 1. Clone upstream horizon-web at pinned commit fa6cf5b and apply ops/patches/*.patch
./ops/bootstrap_horizon.sh

# 2. Sync native Minefactory crates into horizon/crates/horizon-baf2-*
./ops/sync_crates.sh --sync

# 3. Build and relink the WebGPU/WASM client (horizon-client_bg.wasm)
cd horizon && PROFILE=fast BUNDLE=0 DIST=../dist/web/engine ./web/build.sh
```
