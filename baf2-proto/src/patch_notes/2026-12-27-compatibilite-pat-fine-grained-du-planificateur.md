---
audience: internal
category: fix
published_at: 2026-12-27T00:32Z
title: Compatibilité PAT fine-grained du planificateur de déploiement
---
- Le planificateur lit les statuts CI via l'API GitHub Actions (runs et jobs) avec repli check-runs pour fonctionner sans permission Checks sur un dépôt privé.
