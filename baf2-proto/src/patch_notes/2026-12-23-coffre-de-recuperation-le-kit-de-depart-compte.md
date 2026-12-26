---
audience: internal
category: fix
title: Coffre de récupération : le kit de départ compté une seule fois
---
- Quand un invité rejoint un compte qui a déjà une île, le contenu de ses silos et de ses convoyeurs arrive dans un Coffre de récupération (commande /claim_recovery).
- Le kit de départ en est retiré une seule fois par objet. Avant, tout le charbon, la pierre et le bois posés sur les convoyeurs étaient perdus.
- Les machines rangées dans un silo ou posées sur un convoyeur (foreuses, convoyeurs, broyeur, fonderie, silo) ne sont plus retirées du coffre.
- Le kit de départ ne peut plus être récupéré en double par ce moyen.
