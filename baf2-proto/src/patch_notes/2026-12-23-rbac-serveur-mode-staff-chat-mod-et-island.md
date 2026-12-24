---
audience: internal
category: feature
title: RBAC serveur, mode /staff, chat_mod et island_history
---
- Extraction et nettoyage strict des proprietes Velocity mf_* dans player_login_profile, synchronisation RBAC live, mode /staff en quarantaine ACID et commandes de moderation.
- Ajout de island_history.sqlite (5 buckets SHA-256 + rollback), moderation chat (mute/slowmode/anti-spam/liens) et 9 endpoints RPC internes + metriques Prometheus.
