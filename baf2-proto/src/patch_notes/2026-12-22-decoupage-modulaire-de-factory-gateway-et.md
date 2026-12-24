---
audience: internal
category: improvement
title: Decoupage modulaire de factory-gateway et factory-core/storage
---
- Extraction sans changement fonctionnel de factory-core/src/storage.rs (8 sous-modules) et factory-gateway/src/lib.rs (7 sous-modules).
- Mise a jour du garde-fou SQL destructif CI vers le repertoire factory-core/src/storage.
