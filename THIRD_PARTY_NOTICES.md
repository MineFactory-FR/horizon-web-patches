# Third-Party Notices & LGPL-3.0-or-later Compliance

Ce dépôt contient du code original (MIT, sauf mention contraire) ainsi qu'une intégration avec un fork minimal de **`horizon-web`**.

## 1. Horizon (`nobuildersnotools/horizon-web`)

- **Licence upstream** : `LGPL-3.0-or-later` (<https://www.gnu.org/licenses/lgpl-3.0.txt>)
- **Dépôt upstream** : `https://github.com/nobuildersnotools/horizon-web` (branche `web`)
- **Commit épinglé** : `fa6cf5bea3e05e04cb47564cb4894162a5980e2a` (`fa6cf5b`)
- **Chaîne de compilation épinglée** : Rust `nightly-2026-10-14` (`rust-src`, `wasm32-unknown-unknown`), `wasm-bindgen-cli 0.2.130`, `binaryen version_134.a` (`wasm-opt`)
- **Dépôt public de *Corresponding Source* (LGPL-3.0 §4(d))** : `https://github.com/MineFactory-FR/horizon-web-patches` (généré de manière reproductible via [`ops/export_lgpl_source.sh`](ops/export_lgpl_source.sh), incluant `LICENSE`, `COPYING`, `ops/patches/`, `baf2-{proto,server,ui}/`, `packs/skins/default/` et `ops/check_wasm_tables.py`).
- **Modifications locales** : intégralement consignées dans la série thématique [`ops/patches/`](ops/patches/) (gérée via [`ops/horizon_patches.py`](ops/horizon_patches.py)) et les crates natives [`baf2-proto/`](baf2-proto/), [`baf2-server/`](baf2-server/), [`baf2-ui/`](baf2-ui/).
- **Reproductibilité & relinkabilité (LGPL-3.0 §4)** : toute personne recevant le binaire client WebAssembly (`horizon-client_bg.wasm`) dispose via `MineFactory-FR/horizon-web-patches` (et ce dépôt) des sources correspondantes et de la procédure complète pour recompiler/relinker le client :
  ```bash
  ./ops/bootstrap_horizon.sh
  ./ops/sync_crates.sh --sync
  cd horizon && PROFILE=release BUNDLE=0 DIST=../dist/web/engine ./web/build.sh
  ```

## 2. Dépendances majeures

- **Rust workspace (`factory-*`)** : `axum`, `tokio`, `tower-http`, `rusqlite` (SQLite), `argon2`, `webauthn-rs`, `zstd`, `serde`, `tracing` (licences MIT / Apache-2.0 / MPL-2.0 — voir `Cargo.lock`).
- **Web Overlay (`web-overlay/`)** : `vite`, `typescript` (licences MIT / Apache-2.0 — voir `web-overlay/package-lock.json`).
- **Infrastructure** : `Caddy` (Apache-2.0), `cloudflared` (Apache-2.0), `VictoriaMetrics` / `VictoriaLogs` (Apache-2.0).

## 3. Assets & Contenu

Les textures, modèles 3D, sons OGG et recettes `baf2.hmod` sont générés spécifiquement pour le projet (`baf2-mod/generate_baf2_hmod.py`, `baf2-mod/quest_audio.py`, `baf2-mod/chat_font.py`, `texture-pack/build.py`) sans réutilisation d'assets propriétaires de tiers.

Les créations Minefactory fournies pour le titre et la fournaise sont dans `baf2-proto/src/brand/`. Le script de synchronisation appelé par `ops/bootstrap_horizon.sh` les inclut dans le client à la compilation. Les déclinaisons web sont distribuées avec le jeu et le wiki.

## Polices auto-hébergées du site et du chargement

Les sous-ensembles variables Latin et Latin Extended au format WOFF2 sont distribués sous la [SIL Open Font License 1.1](https://openfontlicense.org/open-font-license-official-text/).

- [Inter](https://github.com/rsms/inter/blob/master/LICENSE.txt) © 2016, 2020 The Inter Project Authors
- [JetBrains Mono](https://github.com/JetBrains/JetBrainsMono/blob/master/OFL.txt) © 2020 The JetBrains Mono Project Authors

Les quatre fichiers WOFF2 correspondent aux paquets `@fontsource-variable/inter` et `@fontsource-variable/jetbrains-mono` en version 6.0.1. Les deux distributions incluent les mentions d’origine et la licence intégrale dans [le wiki](wiki/public/font-licenses.txt) et [le client web](web-overlay/public/font-licenses.txt).
