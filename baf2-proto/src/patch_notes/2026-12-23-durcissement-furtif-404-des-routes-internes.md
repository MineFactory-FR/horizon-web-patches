---
audience: internal
category: fix
title: Durcissement furtif 404 des routes internes /internal/staff/*
---
- Verifie X-Internal-Secret via un middleware pre-extracteur avant Json afin de renvoyer 404 (et jamais 415) sans secret.
