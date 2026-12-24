---
audience: internal
category: fix
title: Origine admin.minefactory.fr auto-autorisee et lien Retour Jeu
---
- Inclusion automatique de https://admin.<rp_id> dans ALLOWED_ORIGINS et WebAuthn pour les mutations Staff et le Passkey Step-Up sur le sous-domaine dedie.
- Mise a jour de docker-compose.prod.yml, K8s et du bouton Retour Jeu vers play.<domaine> depuis admin.<domaine>.
