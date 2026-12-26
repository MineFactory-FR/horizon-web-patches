---
audience: internal
category: fix
published_at: 2026-12-26T14:24Z
title: Déduplication silent_os_kill iOS Safari et métrique RAM RUM
---
- Élimine les faux positifs silent_os_kill sur onglets clonés iOS Safari via BroadcastChannel, heartbeat monotone et dédup par tabId.
- Allège les écritures storage WebKit (60 s) et alimente horizon_client_rum_ram_mb avec la mémoire WASM réelle sur Safari et Firefox.
