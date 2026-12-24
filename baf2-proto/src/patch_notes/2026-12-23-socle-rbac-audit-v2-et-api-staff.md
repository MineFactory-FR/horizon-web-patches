---
audience: internal
category: improvement
title: Socle RBAC Staff SSOT, audit v2 et API /api/staff
---
- Ajoute les roles Staff SSOT (player, moderator, admin) et le bootstrap securise dans factory.sqlite v12.
- Ajoute l'API /api/staff/* fail-closed (404 hors role, Passkey Step-Up 5 min), la projection Velocity HMAC et le verrou locked_hidden sur les vitrines.
