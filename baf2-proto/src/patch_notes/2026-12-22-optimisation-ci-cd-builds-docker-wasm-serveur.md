---
audience: internal
category: improvement
title: Optimisation CI/CD, builds Docker/WASM/Serveur et déploiement
---
- Parallélisation des builds OCI, cache source incrémental et suppression des features desktop inutiles sur le serveur.
- Restauration du profil WASM release avec codegen-units=16, -Zthreads=8 et compression brotli/gzip parallèle.
