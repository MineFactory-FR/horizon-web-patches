---
audience: internal
category: improvement
title: Modularisation de baf2-proto et baf2-server (ADR-0017)
---
- Extraction sans changement de comportement de baf2-proto/src/lib.rs en 7 sous-modules et alignement de import-ssot.mjs et Dockerfile.wiki.
- Extraction de baf2-server/src/lib.rs en 11 sous-modules (18 723 -> 2 987 lignes) et retrait du code mort provision_hub_plaza.
