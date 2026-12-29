---
audience: internal
category: fix
published_at: 2026-12-29T14:21Z
title: Fiabilisation boot mobile WebView et iOS WKWebView
---
- Protège les promesses Stage A contre les rejets orphelins, ajoute un retry sur l'import module et route les navigateurs WKWebView iOS vers Tier 2.
- Filtre les aborts de fermeture d'onglet/WebView avant la télémétrie SLO et diffère le dispatch resize hors pile synchrone.
