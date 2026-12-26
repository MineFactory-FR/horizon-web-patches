---
audience: internal
category: fix
published_at: 2026-12-26T14:24Z
title: File ICE WebRTC et garde canvas prêt pour Écran TV
---
- Mise en file d'attente des candidats ICE précoces avant setRemoteDescription côté hôte et récepteur /tv.
- Attente de la frame 2 (>= 64x64) avant captureStream au démarrage à froid mobile et encodage 720p 30 fps sur smartphones Retina.
