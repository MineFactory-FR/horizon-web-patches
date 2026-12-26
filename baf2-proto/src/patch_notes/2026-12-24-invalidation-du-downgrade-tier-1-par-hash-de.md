---
audience: internal
category: fix
published_at: 2026-12-24T18:43Z
title: Invalidation du downgrade Tier 1 par hash de build
---
- Le basculement temporaire vers Tier 2 après erreur fatale est lié au hash du build moteur et s'efface automatiquement au déploiement suivant ou via ?tier=t1.
