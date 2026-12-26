//! Community Commands, Strict Role-Based Command Visibility, Consent-Only `/visit`,
//! `/tpa` / `/tpahere`, Whispers (`/msg`, `/r`, `/ignore`) & Role-Filtered `/help` (`ADR-0012`).
//!
//! Security & UX Invariant:
//! - Players NEVER see commands above their active permission level (`0` = Joueur,
//!   `2` = Modérateur, `4` = Admin/OP) in either client tab-completion (`C::Commands`) or `/help`.
//! - `/visit <joueur>` ALWAYS requires explicit approval (`/visit accept`) — never instant TP!
//! - `/tpa` and `/tpahere` are strictly blocked inside PvP-active Wilds zones (anti-ambush / anti-combat-log).

use std::collections::{HashMap, HashSet};

use horizon_baf2_proto::PatchNote;

/// Consent request expiration (`60 s = 1200 ticks`).
pub const REQUEST_EXPIRY_TICKS: u64 = 1200;
/// Anti-spam cooldown between requests from the same sender to the same target (`8 s = 160 ticks`).
pub const REQUEST_COOLDOWN_TICKS: u64 = 160;

/// Minimum permission role required to see and invoke a command.
pub const ROLE_PLAYER: u8 = 0;
pub const ROLE_MOD: u8 = 2;
pub const ROLE_ADMIN: u8 = 4;

/// Declarative entry in the Minefactory command catalog.
#[derive(Clone, Copy, Debug)]
pub struct CommandHelpEntry {
    #[allow(dead_code)]
    pub root: &'static str,
    pub usage: &'static str,
    pub category: &'static str,
    pub summary: &'static str,
    pub min_role: u8,
    pub sandbox_only: bool,
}

/// Complete, role-classified command catalog shown in `/help` and enforced in `player_commands_sent`.
pub const COMMAND_CATALOG: &[CommandHelpEntry] = &[
    // --- Île & Voyages (Role 0) ---
    CommandHelpEntry {
        root: "home",
        usage: "/home",
        category: "Île & Voyages",
        summary: "Retourner sur votre île (canalisation 3s en Wilds PvP)",
        min_role: ROLE_PLAYER,
        sandbox_only: false,
    },
    CommandHelpEntry {
        root: "spawn",
        usage: "/spawn (ou /hub)",
        category: "Île & Voyages",
        summary: "Rejoindre la place du Hub communautaire",
        min_role: ROLE_PLAYER,
        sandbox_only: false,
    },
    CommandHelpEntry {
        root: "wilds",
        usage: "/wilds",
        category: "Île & Voyages",
        summary: "Chute libre dans le Wild, à un endroit au hasard",
        min_role: ROLE_PLAYER,
        sandbox_only: false,
    },
    CommandHelpEntry {
        root: "wp",
        usage: "/wp [clear|death|drop|star]",
        category: "Île & Voyages",
        summary: "Gérer votre repère (waypoint) actif dans The Wilds",
        min_role: ROLE_PLAYER,
        sandbox_only: false,
    },
    CommandHelpEntry {
        root: "island",
        usage: "/is [home|info|name <nom>|members|kick <j>|privacy <public|private>]",
        category: "Île & Voyages",
        summary: "Gérer votre île, son nom, ses membres et ses visiteurs",
        min_role: ROLE_PLAYER,
        sandbox_only: false,
    },
    CommandHelpEntry {
        root: "factory",
        usage: "/factory",
        category: "Île & Voyages",
        summary: "Statistiques énergie, machines et convoyeurs de votre île",
        min_role: ROLE_PLAYER,
        sandbox_only: false,
    },
    CommandHelpEntry {
        root: "islands",
        usage: "/islands",
        category: "Île & Voyages",
        summary: "Nombre d'îles actives en cluster sur la Map Îles",
        min_role: ROLE_PLAYER,
        sandbox_only: false,
    },
    // --- Communauté & Téléportations sous accord (Role 0) ---
    CommandHelpEntry {
        root: "visit",
        usage: "/visit <joueur> | accept | deny | cancel | kick <joueur>",
        category: "Communauté",
        summary: "Demander à visiter une île (accord obligatoire, lecture seule)",
        min_role: ROLE_PLAYER,
        sandbox_only: false,
    },
    CommandHelpEntry {
        root: "tpa",
        usage: "/tpa <joueur> · /tpahere <joueur>",
        category: "Communauté",
        summary: "Demander une téléportation mutuelle (hors zones PvP)",
        min_role: ROLE_PLAYER,
        sandbox_only: false,
    },
    CommandHelpEntry {
        root: "tpaccept",
        usage: "/tpaccept [joueur] · /tpdeny [joueur] · /tpcancel",
        category: "Communauté",
        summary: "Accepter, refuser ou annuler une demande de téléportation",
        min_role: ROLE_PLAYER,
        sandbox_only: false,
    },
    CommandHelpEntry {
        root: "msg",
        usage: "/msg <joueur> <message> (ou /w, /tell, /r <msg>)",
        category: "Communauté",
        summary: "Envoyer un message privé ou répondre au dernier",
        min_role: ROLE_PLAYER,
        sandbox_only: false,
    },
    CommandHelpEntry {
        root: "ignore",
        usage: "/ignore <joueur> · /unignore <joueur>",
        category: "Communauté",
        summary: "Bloquer ou débloquer les messages/demandes d'un joueur",
        min_role: ROLE_PLAYER,
        sandbox_only: false,
    },
    CommandHelpEntry {
        root: "list",
        usage: "/list (ou /who)",
        category: "Communauté",
        summary: "Afficher les joueurs en ligne (pseudos cliquables)",
        min_role: ROLE_PLAYER,
        sandbox_only: false,
    },
    CommandHelpEntry {
        root: "profile",
        usage: "/profile [joueur] (ou /social, /joueur)",
        category: "Communauté",
        summary: "Ouvrir le profil social & actions rapides d'un joueur",
        min_role: ROLE_PLAYER,
        sandbox_only: false,
    },
    CommandHelpEntry {
        root: "me",
        usage: "/me <action>",
        category: "Communauté",
        summary: "Envoyer un message d'action dans le chat",
        min_role: ROLE_PLAYER,
        sandbox_only: false,
    },
    CommandHelpEntry {
        root: "couleur",
        usage: "/couleur [pseudo|texte] [couleur] · /couleur reset",
        category: "Communauté",
        summary: "Colorer votre pseudo et vos messages (palette à cliquer)",
        min_role: ROLE_PLAYER,
        sandbox_only: false,
    },
    // --- Co-op & Commerce (Role 0) ---
    CommandHelpEntry {
        root: "coop",
        usage: "/coop · /coop_join <code> · /coop_kick <j> · /coop_leave",
        category: "Co-op & Commerce",
        summary: "Inviter des amis sur votre île et gérer votre équipe",
        min_role: ROLE_PLAYER,
        sandbox_only: false,
    },
    CommandHelpEntry {
        root: "trade",
        usage: "/trade <joueur> · /trade_accept · /trade_add <qte> · /trade_confirm",
        category: "Co-op & Commerce",
        summary: "Échange sécurisé atomique anti-duplication",
        min_role: ROLE_PLAYER,
        sandbox_only: false,
    },
    CommandHelpEntry {
        root: "privacy",
        usage: "/privacy <public|private>",
        category: "Co-op & Commerce",
        summary: "Ouvrir aux demandes de visite ou fermer votre île",
        min_role: ROLE_PLAYER,
        sandbox_only: false,
    },
    CommandHelpEntry {
        root: "leaderboard",
        usage: "/leaderboard",
        category: "Co-op & Commerce",
        summary: "Top 10 des îles industrielles de play.minefactory.fr",
        min_role: ROLE_PLAYER,
        sandbox_only: false,
    },
    CommandHelpEntry {
        root: "claim_recovery",
        usage: "/claim_recovery",
        category: "Co-op & Commerce",
        summary: "Récupérer un coffre de fusion de compte en attente",
        min_role: ROLE_PLAYER,
        sandbox_only: false,
    },
    // --- Progression & Préférences (Role 0) ---
    CommandHelpEntry {
        root: "achievements",
        usage: "/achievements (ou /succes, touche L)",
        category: "Progression",
        summary: "Ouvrir vos succès Minefactory",
        min_role: ROLE_PLAYER,
        sandbox_only: false,
    },
    CommandHelpEntry {
        root: "patchnotes",
        usage: "/patchnotes (ou /nouveautes, touche N)",
        category: "Progression",
        summary: "Lire les nouveautés des dernières mises à jour",
        min_role: ROLE_PLAYER,
        sandbox_only: false,
    },
    CommandHelpEntry {
        root: "step",
        usage: "/step [on|off]",
        category: "Progression",
        summary: "Activer/désactiver la montée auto 1 bloc",
        min_role: ROLE_PLAYER,
        sandbox_only: false,
    },
    CommandHelpEntry {
        root: "rd",
        usage: "/rd [on|off]",
        category: "Progression",
        summary: "Activer/désactiver la Render Distance Dynamique",
        min_role: ROLE_PLAYER,
        sandbox_only: false,
    },
    CommandHelpEntry {
        root: "report",
        usage: "/report <joueur> <motif>",
        category: "Communauté",
        summary: "Signaler un joueur à l'équipe de modération",
        min_role: ROLE_PLAYER,
        sandbox_only: false,
    },
    CommandHelpEntry {
        root: "discord",
        usage: "/discord",
        category: "Communauté",
        summary: "Lien du serveur Discord officiel Minefactory",
        min_role: ROLE_PLAYER,
        sandbox_only: false,
    },
    CommandHelpEntry {
        root: "support",
        usage: "/support",
        category: "Communauté",
        summary: "Soutenir Minefactory (100 % non-P2W · lien minefactory.fr/support/)",
        min_role: ROLE_PLAYER,
        sandbox_only: false,
    },
    CommandHelpEntry {
        root: "badge",
        usage: "/badge [on|off]",
        category: "Communauté",
        summary: "Afficher ou masquer votre badge cosmétique [Fondateur] en chat",
        min_role: ROLE_PLAYER,
        sandbox_only: false,
    },
    CommandHelpEntry {
        root: "help",
        usage: "/help [page]",
        category: "Progression",
        summary: "Afficher l'aide des commandes autorisées pour votre rôle",
        min_role: ROLE_PLAYER,
        sandbox_only: false,
    },
    // --- Modération (Role 2+) ---
    CommandHelpEntry {
        root: "staff",
        usage: "/staff [on|off] · /fly · /god · /vanish · /speed <1|2|4>",
        category: "Modération",
        summary: "Basculer en mode Staff isolé (inventaire survie sauvegardé) et pouvoirs",
        min_role: ROLE_MOD,
        sandbox_only: false,
    },
    CommandHelpEntry {
        root: "sc",
        usage: "/sc <message>",
        category: "Modération",
        summary: "Envoyer un message sur le canal privé Staff Chat",
        min_role: ROLE_MOD,
        sandbox_only: false,
    },
    CommandHelpEntry {
        root: "invsee",
        usage: "/invsee <joueur> · /unstuck <joueur> · /freeze <joueur> · /summon <joueur>",
        category: "Modération",
        summary: "Inspecter l'inventaire, débloquer, geler ou téléporter un joueur",
        min_role: ROLE_MOD,
        sandbox_only: false,
    },
    CommandHelpEntry {
        root: "admin",
        usage: "/admin <panel|visit|status|edit_override|quarantine|snapshot|rollback|recovery|lab>",
        category: "Admin",
        summary: "Outils d'administration, snapshots d'îles et Admin Lab",
        min_role: ROLE_MOD,
        sandbox_only: false,
    },
    // --- Admin / Sandbox (Role 4+) ---
    CommandHelpEntry {
        root: "back",
        usage: "/back",
        category: "Admin",
        summary: "Revenir à la position précédente (anti-retour PvP & combat-log 60s/90s)",
        min_role: ROLE_ADMIN,
        sandbox_only: false,
    },
    CommandHelpEntry {
        root: "wilds_reset",
        usage: "/wilds_reset",
        category: "Admin",
        summary: "Déclencher manuellement la régénération ping-pong de The Wilds",
        min_role: ROLE_ADMIN,
        sandbox_only: false,
    },
    CommandHelpEntry {
        root: "kit",
        usage: "/kit",
        category: "Admin",
        summary: "Réoctroyer le kit de démarrage Minefactory",
        min_role: ROLE_ADMIN,
        sandbox_only: false,
    },
    CommandHelpEntry {
        root: "give_mf",
        usage: "/give_mf <item> <count>",
        category: "Admin",
        summary: "Donner un item Minefactory (OP / Sandbox)",
        min_role: ROLE_ADMIN,
        sandbox_only: true,
    },
    CommandHelpEntry {
        root: "set_tier",
        usage: "/set_tier <1..15>",
        category: "Admin",
        summary: "Définir le Tier du Homestead Core (OP / Sandbox)",
        min_role: ROLE_ADMIN,
        sandbox_only: true,
    },
    CommandHelpEntry {
        root: "all",
        usage: "/all · /reactor · /fresh",
        category: "Admin",
        summary: "Basculer sur l'île Sandbox ALL / Réacteur",
        min_role: ROLE_ADMIN,
        sandbox_only: true,
    },
];

/// Exact allowlist of root commands visible and executable by regular players (`permission == 0`).
/// Any command NOT in this allowlist is strictly stripped from `C::Commands` for level 0 players!
pub const PLAYER_ALLOWED_ROOTS: &[&str] = &[
    "home",
    "hub",
    "spawn",
    "wilds",
    "wp",
    "waypoint",
    "is",
    "island",
    "islands",
    "factory",
    "visit",
    "tpa",
    "tpahere",
    "tpaccept",
    "tpdeny",
    "tpcancel",
    "msg",
    "w",
    "tell",
    "r",
    "ignore",
    "unignore",
    "list",
    "who",
    "profile",
    "social",
    "joueur",
    "me",
    "coop",
    "coop_join",
    "coop_kick",
    "coop_leave",
    "privacy",
    "leaderboard",
    "claim_recovery",
    "trade",
    "trade_accept",
    "trade_add",
    "trade_confirm",
    "trade_cancel",
    "achievements",
    "succes",
    "patchnotes",
    "nouveautes",
    "couleur",
    "color",
    "step",
    "rd",
    "report",
    "discord",
    "support",
    "soutenir",
    "donate",
    "badge",
    "fondateur",
    "founder",
    "help",
];

/// Additional roots allowed for Moderators (`permission == 2..=3`, `ADR-0018` DA-11).
/// `wilds_reset`, `ban`, `pardon`, `gamemode`, `clear`, and `effect` are strictly reserved for Admins.
pub const MOD_ALLOWED_EXTRA_ROOTS: &[&str] = &[
    "staff",
    "fly",
    "god",
    "vanish",
    "speed",
    "sc",
    "invsee",
    "unstuck",
    "freeze",
    "unfreeze",
    "summon",
    "admin",
    "kick",
    "tp",
    "teleport",
    "say",
    "spectate",
];

/// Minimum permission role required to execute a Minefactory mod root command.
pub fn required_role_for_mod_root(root: &str, allow_sandbox: bool) -> u8 {
    match root {
        "staff" | "fly" | "god" | "vanish" | "speed" | "sc" | "invsee" | "unstuck"
        | "freeze" | "unfreeze" | "summon" | "admin" => {
            ROLE_MOD
        }
        "wilds_reset" | "back" => ROLE_ADMIN,
        "kit" => {
            if allow_sandbox {
                ROLE_PLAYER
            } else {
                ROLE_ADMIN
            }
        }
        "give_mf" | "give_baf2" | "set_tier" | "all" | "reactor" | "fresh" => {
            if allow_sandbox {
                ROLE_PLAYER
            } else {
                ROLE_ADMIN
            }
        }
        _ => ROLE_PLAYER,
    }
}

/// Strictly checks whether a player with `permission` is allowed to see/use `root`.
pub fn is_root_allowed_for_role(root: &str, permission: u8, allow_sandbox: bool) -> bool {
    let r = root.trim_start_matches('/').to_ascii_lowercase();
    if permission >= ROLE_ADMIN {
        return true;
    }
    if PLAYER_ALLOWED_ROOTS.contains(&r.as_str()) {
        return true;
    }
    if allow_sandbox
        && matches!(r.as_str(), "kit" | "give_mf" | "give_baf2" | "set_tier" | "all" | "reactor" | "fresh")
    {
        return true;
    }
    if permission >= ROLE_MOD && MOD_ALLOWED_EXTRA_ROOTS.contains(&r.as_str()) {
        return true;
    }
    false
}

/// Filters Horizon's outgoing `C::Commands` root list for a player so NO higher-role command
/// ever appears in chat tab-completion or syntax highlighting (`ADR-0012`).
pub fn filter_command_roots_for_role(permission: u8, allow_sandbox: bool, names: &mut Vec<String>) {
    names.retain(|name| is_root_allowed_for_role(name, permission, allow_sandbox));
}

/// Renders strictly role-filtered `/help` pages for the calling player.
pub fn render_role_help(permission: u8, allow_sandbox: bool, requested_page: usize) -> Vec<String> {
    let visible: Vec<&CommandHelpEntry> = COMMAND_CATALOG
        .iter()
        .filter(|e| {
            if e.sandbox_only && !allow_sandbox && permission < ROLE_ADMIN {
                return false;
            }
            if allow_sandbox && e.sandbox_only {
                return true;
            }
            permission >= e.min_role
        })
        .collect();

    const PER_PAGE: usize = 8;
    let total_pages = visible.len().div_ceil(PER_PAGE).max(1);
    let page = requested_page.clamp(1, total_pages);
    let start = (page - 1) * PER_PAGE;
    let end = (start + PER_PAGE).min(visible.len());

    let role_lbl = if permission >= ROLE_ADMIN {
        "Admin"
    } else if permission >= ROLE_MOD {
        "Modérateur"
    } else {
        "Joueur"
    };

    let mut lines = vec![format!(
        "=== Aide Commandes ({role_lbl}) — Page {page}/{total_pages} ==="
    )];
    for entry in &visible[start..end] {
        lines.push(format!(
            "[{}] {} — {}",
            entry.category, entry.usage, entry.summary
        ));
    }
    if total_pages > 1 {
        let next = if page < total_pages { page + 1 } else { 1 };
        lines.push(format!("Tapez /help {next} pour la page suivante."));
    }
    lines
}

/// How long after its date the newest patch note is still announced to players who join.
pub const PATCH_NOTE_HINT_DAYS: i64 = 14;

/// The newest patch note, as long as it is recent enough to tell a joining player about.
/// Tolerates `-1` day for UTC+N timezone rollovers while rejecting far-future dates.
pub fn patch_note_to_announce(note: Option<&PatchNote>, now_unix: i64) -> Option<&PatchNote> {
    let note = note?;
    let age_days = now_unix.div_euclid(86_400) - note.epoch_day()?;
    (-1..=PATCH_NOTE_HINT_DAYS).contains(&age_days).then_some(note)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingVisitRequest {
    pub requester: u128,
    pub requester_name: String,
    pub host_player: u128,
    pub host_name: String,
    pub island_id: String,
    pub island_name: String,
    pub expires_tick: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingTpaRequest {
    pub sender: u128,
    pub sender_name: String,
    pub target: u128,
    pub target_name: String,
    /// `false` = `/tpa` (sender teleports to target), `true` = `/tpahere` (target teleports to sender).
    pub here: bool,
    pub expires_tick: u64,
}

/// Anti-brute-force window for invalid `/coop_join` codes (`60 s = 1200 ticks`).
pub const COOP_JOIN_WINDOW_TICKS: u64 = 1200;
/// Maximum invalid `/coop_join` attempts per player within [`COOP_JOIN_WINDOW_TICKS`].
pub const COOP_JOIN_MAX_FAILURES: usize = 5;

/// Manages consent-only `/visit`, `/tpa` / `/tpahere`, `/msg` + `/r`, `/ignore`, and `/coop_join` rate limiting.
#[derive(Default)]
pub struct SocialManager {
    visit_requests: Vec<PendingVisitRequest>,
    tpa_requests: Vec<PendingTpaRequest>,
    cooldowns: HashMap<(u128, u128), u64>,
    last_whisper_peer: HashMap<u128, u128>,
    ignored: HashMap<u128, HashSet<u128>>,
    coop_join_failures: HashMap<u128, Vec<u64>>,
}

impl SocialManager {
    /// Lists all unexpired incoming `/visit` (for host or shared active island) and `/tpa`/`/tpahere`
    /// requests actionable in 1 click inside `(B) Équipe & Accès` (`ADR-0021`).
    pub fn list_pending_requests_for(
        &self,
        target_uuid: u128,
        active_island_id: Option<&str>,
        tick: u64,
    ) -> Vec<horizon_baf2_proto::PendingSocialRequestView> {
        let mut out = Vec::new();
        for r in &self.visit_requests {
            if tick >= r.expires_tick {
                continue;
            }
            let for_me = r.host_player == target_uuid
                || active_island_id.is_some_and(|aid| aid == r.island_id);
            if for_me {
                out.push(horizon_baf2_proto::PendingSocialRequestView {
                    kind: "visit".to_owned(),
                    requester_name: r.requester_name.clone(),
                    expires_in_secs: r.expires_tick.saturating_sub(tick) / 20,
                });
            }
        }
        for r in &self.tpa_requests {
            if tick >= r.expires_tick {
                continue;
            }
            if r.target == target_uuid {
                out.push(horizon_baf2_proto::PendingSocialRequestView {
                    kind: if r.here { "tpahere" } else { "tpa" }.to_owned(),
                    requester_name: r.sender_name.clone(),
                    expires_in_secs: r.expires_tick.saturating_sub(tick) / 20,
                });
            }
        }
        out
    }

    pub fn count_pending_requests_for(
        &self,
        target_uuid: u128,
        active_island_id: Option<&str>,
        tick: u64,
    ) -> u8 {
        self.list_pending_requests_for(target_uuid, active_island_id, tick)
            .len()
            .min(u8::MAX as usize) as u8
    }

    /// Takes a matching pending `/visit` request addressed either directly to `host_player` OR to
    /// their active Co-op `island_id` so Co-op partners can also approve visits from `(B)`.
    pub fn take_visit_for_host_or_island(
        &mut self,
        host_player: u128,
        active_island_id: Option<&str>,
        requester_name: Option<&str>,
        tick: u64,
    ) -> Option<PendingVisitRequest> {
        self.gc_expired(tick);
        let needle = requester_name.map(|s| s.trim().to_ascii_lowercase());
        let idx = self.visit_requests.iter().rposition(|r| {
            let matches_host = r.host_player == host_player
                || active_island_id.is_some_and(|aid| aid == r.island_id);
            matches_host
                && needle
                    .as_deref()
                    .is_none_or(|n| n.is_empty() || r.requester_name.to_ascii_lowercase() == n)
        })?;
        Some(self.visit_requests.remove(idx))
    }

    pub fn gc_expired(&mut self, tick: u64) -> (Vec<PendingVisitRequest>, Vec<PendingTpaRequest>) {
        let mut exp_v = Vec::new();
        self.visit_requests.retain(|r| {
            if tick >= r.expires_tick {
                exp_v.push(r.clone());
                false
            } else {
                true
            }
        });
        let mut exp_t = Vec::new();
        self.tpa_requests.retain(|r| {
            if tick >= r.expires_tick {
                exp_t.push(r.clone());
                false
            } else {
                true
            }
        });
        self.cooldowns.retain(|_, &mut until| tick < until);
        self.coop_join_failures.retain(|_, attempts| {
            attempts.retain(|&ts| tick.saturating_sub(ts) < COOP_JOIN_WINDOW_TICKS);
            !attempts.is_empty()
        });
        (exp_v, exp_t)
    }

    pub fn clear_player(&mut self, uuid: u128) {
        self.visit_requests
            .retain(|r| r.requester != uuid && r.host_player != uuid);
        self.tpa_requests
            .retain(|r| r.sender != uuid && r.target != uuid);
        self.last_whisper_peer.remove(&uuid);
        self.ignored.remove(&uuid);
        self.coop_join_failures.remove(&uuid);
    }

    /// Replaces `owner`'s in-memory ignore set from persisted SQLite rows on login (`P0-26`).
    pub fn load_ignored(&mut self, owner: u128, blocked: impl IntoIterator<Item = u128>) {
        let set: HashSet<u128> = blocked.into_iter().filter(|&b| b != owner).collect();
        if set.is_empty() {
            self.ignored.remove(&owner);
        } else {
            self.ignored.insert(owner, set);
        }
    }

    /// Cancels all pending `/visit` requests targeting `island_id` (e.g. when switched to `/privacy private`, `P0-23`).
    pub fn cancel_visits_for_island(&mut self, island_id: &str) -> Vec<PendingVisitRequest> {
        let mut out = Vec::new();
        self.visit_requests.retain(|r| {
            if r.island_id == island_id {
                out.push(r.clone());
                false
            } else {
                true
            }
        });
        out
    }

    /// Returns remaining cooldown seconds if `player` hit the `/coop_join` brute-force limit (`P0-23`).
    pub fn coop_join_retry_after_secs(&mut self, player: u128, tick: u64) -> Option<u64> {
        let attempts = self.coop_join_failures.get_mut(&player)?;
        attempts.retain(|&ts| tick.saturating_sub(ts) < COOP_JOIN_WINDOW_TICKS);
        if attempts.len() >= COOP_JOIN_MAX_FAILURES {
            let oldest = attempts.first().copied().unwrap_or(tick);
            let rem_ticks = COOP_JOIN_WINDOW_TICKS.saturating_sub(tick.saturating_sub(oldest));
            Some(rem_ticks.div_ceil(20).max(1))
        } else {
            None
        }
    }

    pub fn record_coop_join_failure(&mut self, player: u128, tick: u64) {
        let attempts = self.coop_join_failures.entry(player).or_default();
        attempts.retain(|&ts| tick.saturating_sub(ts) < COOP_JOIN_WINDOW_TICKS);
        attempts.push(tick);
    }

    pub fn is_ignoring(&self, target: u128, sender: u128) -> bool {
        self.ignored
            .get(&target)
            .is_some_and(|set| set.contains(&sender))
    }

    pub fn ignore_player(&mut self, owner: u128, blocked: u128) -> bool {
        if owner == blocked {
            return false;
        }
        self.ignored.entry(owner).or_default().insert(blocked)
    }

    pub fn unignore_player(&mut self, owner: u128, blocked: u128) -> bool {
        self.ignored
            .get_mut(&owner)
            .is_some_and(|set| set.remove(&blocked))
    }

    pub fn record_whisper(&mut self, sender: u128, target: u128) {
        self.last_whisper_peer.insert(sender, target);
        self.last_whisper_peer.insert(target, sender);
    }

    pub fn last_whisper_target(&self, sender: u128) -> Option<u128> {
        self.last_whisper_peer.get(&sender).copied()
    }

    /// Pending incoming `/tpa` / `/tpahere` sender names for `target` (for server Tab-completion).
    pub fn pending_tpa_senders_for(&self, target: u128, tick: u64) -> Vec<String> {
        let mut out = Vec::new();
        for req in self.tpa_requests.iter().rev() {
            if req.target == target
                && tick < req.expires_tick
                && !out.iter().any(|n: &String| n.eq_ignore_ascii_case(&req.sender_name))
            {
                out.push(req.sender_name.clone());
            }
        }
        out
    }

    /// Pending incoming `/visit` requester names for `host_player` (for server Tab-completion).
    pub fn pending_visit_requesters_for(&self, host_player: u128, tick: u64) -> Vec<String> {
        let mut out = Vec::new();
        for req in self.visit_requests.iter().rev() {
            if req.host_player == host_player
                && tick < req.expires_tick
                && !out.iter().any(|n: &String| n.eq_ignore_ascii_case(&req.requester_name))
            {
                out.push(req.requester_name.clone());
            }
        }
        out
    }

    /// Creates a consent-only `/visit` request (`60 s` expiry, anti-spam cooldown).
    #[allow(clippy::too_many_arguments)]
    pub fn create_visit_request(
        &mut self,
        requester: u128,
        requester_name: String,
        host_player: u128,
        host_name: String,
        island_id: String,
        island_name: String,
        tick: u64,
    ) -> Result<PendingVisitRequest, String> {
        if requester == host_player {
            return Err("Utilisez /home pour retourner sur votre propre île.".to_owned());
        }
        if self.is_ignoring(host_player, requester) {
            return Err(format!("{host_name} n'accepte pas vos demandes."));
        }
        if let Some(&until) = self.cooldowns.get(&(requester, host_player))
            && tick < until
        {
            let secs = (until - tick).div_ceil(20).max(1);
            return Err(format!(
                "Patientez encore {secs}s avant de renvoyer une demande à {host_name}."
            ));
        }
        self.visit_requests
            .retain(|r| !(r.requester == requester && r.host_player == host_player));
        let req = PendingVisitRequest {
            requester,
            requester_name,
            host_player,
            host_name,
            island_id,
            island_name,
            expires_tick: tick.saturating_add(REQUEST_EXPIRY_TICKS),
        };
        self.visit_requests.push(req.clone());
        self.cooldowns
            .insert((requester, host_player), tick.saturating_add(REQUEST_COOLDOWN_TICKS));
        Ok(req)
    }

    /// Takes a pending `/visit` request targeted at `host_player` (matching optional requester name
    /// or the most recent incoming request).
    pub fn take_visit_for_host(
        &mut self,
        host_player: u128,
        requester_filter: Option<&str>,
        tick: u64,
    ) -> Option<PendingVisitRequest> {
        let filter = requester_filter.map(|s| s.trim()).filter(|s| !s.is_empty());
        let idx = self.visit_requests.iter().rposition(|r| {
            r.host_player == host_player
                && tick < r.expires_tick
                && filter.is_none_or(|f| r.requester_name.eq_ignore_ascii_case(f))
        })?;
        Some(self.visit_requests.remove(idx))
    }

    /// Cancels all outgoing `/visit` requests from `requester`.
    pub fn cancel_visit_from(&mut self, requester: u128) -> Vec<PendingVisitRequest> {
        let mut out = Vec::new();
        self.visit_requests.retain(|r| {
            if r.requester == requester {
                out.push(r.clone());
                false
            } else {
                true
            }
        });
        out
    }

    /// Creates a consent-only `/tpa` or `/tpahere` request (`60 s` expiry).
    pub fn create_tpa_request(
        &mut self,
        sender: u128,
        sender_name: String,
        target: u128,
        target_name: String,
        here: bool,
        tick: u64,
    ) -> Result<PendingTpaRequest, String> {
        if sender == target {
            return Err("Vous ne pouvez pas vous envoyer de demande à vous-même.".to_owned());
        }
        if self.is_ignoring(target, sender) {
            return Err(format!("{target_name} n'accepte pas vos demandes."));
        }
        if let Some(&until) = self.cooldowns.get(&(sender, target))
            && tick < until
        {
            let secs = (until - tick).div_ceil(20).max(1);
            return Err(format!(
                "Patientez encore {secs}s avant de renvoyer une demande à {target_name}."
            ));
        }
        self.tpa_requests
            .retain(|r| !(r.sender == sender && r.target == target));
        let req = PendingTpaRequest {
            sender,
            sender_name,
            target,
            target_name,
            here,
            expires_tick: tick.saturating_add(REQUEST_EXPIRY_TICKS),
        };
        self.tpa_requests.push(req.clone());
        self.cooldowns
            .insert((sender, target), tick.saturating_add(REQUEST_COOLDOWN_TICKS));
        Ok(req)
    }

    /// Takes a pending `/tpa` or `/tpahere` request directed to `target`.
    pub fn take_tpa_for_target(
        &mut self,
        target: u128,
        sender_filter: Option<&str>,
        tick: u64,
    ) -> Option<PendingTpaRequest> {
        let filter = sender_filter.map(|s| s.trim()).filter(|s| !s.is_empty());
        let idx = self.tpa_requests.iter().rposition(|r| {
            r.target == target
                && tick < r.expires_tick
                && filter.is_none_or(|f| r.sender_name.eq_ignore_ascii_case(f))
        })?;
        Some(self.tpa_requests.remove(idx))
    }

    /// Cancels all outgoing `/tpa` / `/tpahere` requests from `sender`.
    pub fn cancel_tpa_from(&mut self, sender: u128) -> Vec<PendingTpaRequest> {
        let mut out = Vec::new();
        self.tpa_requests.retain(|r| {
            if r.sender == sender {
                out.push(r.clone());
                false
            } else {
                true
            }
        });
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use horizon_baf2_proto::PatchNoteCategory;

    #[test]
    fn a_joining_player_hears_about_the_newest_patch_note_for_two_weeks() {
        let note = PatchNote {
            id: "2026-12-22-exemple",
            date: "2026-12-22",
            published_at: "2026-12-22T12:00Z",
            version: "v7.5.0",
            category: PatchNoteCategory::Feature,
            title: "Journal des nouveautés",
            title_en: "In-game patch notes",
            lines: &["Une ligne."],
            lines_en: &["One line."],
        };
        let day = 86_400;
        let published = 20_809 * day;
        assert_eq!(patch_note_to_announce(Some(&note), published + 3_600).map(|n| n.id), Some(note.id));
        assert!(patch_note_to_announce(Some(&note), published - day).is_some());
        assert!(patch_note_to_announce(Some(&note), published - 2 * day).is_none());
        assert!(patch_note_to_announce(Some(&note), published + PATCH_NOTE_HINT_DAYS * day).is_some());
        assert!(patch_note_to_announce(Some(&note), published + (PATCH_NOTE_HINT_DAYS + 1) * day).is_none());
        assert!(patch_note_to_announce(None, published).is_none());
        // Every player command has its page in `/help`.
        assert!(COMMAND_CATALOG.iter().any(|entry| entry.root == "patchnotes"));
    }

    #[test]
    fn role_filter_never_exposes_higher_role_commands_to_players() {
        let mut roots: Vec<String> = vec![
            "home",
            "hub",
            "spawn",
            "visit",
            "tpa",
            "tpahere",
            "tpaccept",
            "msg",
            "r",
            "list",
            "achievements",
            "patchnotes",
            "nouveautes",
            "help",
            "wilds_reset",
            "give_mf",
            "set_tier",
            "all",
            "reactor",
            "kit",
            "op",
            "deop",
            "gamemode",
            "tp",
            "ban",
            "stop",
            "seed",
            "advancement",
            "trigger",
            "teammsg",
            "forceload",
        ]
        .into_iter()
        .map(String::from)
        .collect();

        // Role 0 (Player, prod): ZERO admin/mod/vanilla-cheat commands!
        let mut p0 = roots.clone();
        filter_command_roots_for_role(ROLE_PLAYER, false, &mut p0);
        for allowed in [
            "home",
            "spawn",
            "visit",
            "tpa",
            "tpahere",
            "msg",
            "list",
            "achievements",
            "patchnotes",
            "nouveautes",
            "help",
        ] {
            assert!(p0.iter().any(|r| r == allowed), "missing player cmd {allowed}");
        }
        for forbidden in [
            "wilds_reset",
            "give_mf",
            "set_tier",
            "all",
            "reactor",
            "kit",
            "op",
            "deop",
            "gamemode",
            "tp",
            "ban",
            "stop",
            "seed",
            "advancement",
            "trigger",
            "teammsg",
            "forceload",
        ] {
            assert!(
                !p0.iter().any(|r| r == forbidden),
                "higher-role cmd leaked to player: {forbidden}"
            );
        }

        // Role 2 (Mod): gets staff tools & tp, still NEVER sees wilds_reset/op/stop/give_mf/set_tier/gamemode/clear/effect!
        let mut p2 = roots.clone();
        p2.push("staff".into());
        p2.push("vanish".into());
        p2.push("admin".into());
        filter_command_roots_for_role(ROLE_MOD, false, &mut p2);
        assert!(!p2.iter().any(|r| r == "wilds_reset"));
        assert!(p2.iter().any(|r| r == "staff"));
        assert!(p2.iter().any(|r| r == "vanish"));
        assert!(p2.iter().any(|r| r == "admin"));
        assert!(p2.iter().any(|r| r == "tp"));
        assert!(!p2.iter().any(|r| r == "op"));
        assert!(!p2.iter().any(|r| r == "give_mf"));
        assert!(!p2.iter().any(|r| r == "stop"));
        assert!(!p2.iter().any(|r| r == "gamemode"));
        assert!(!is_root_allowed_for_role("clear", ROLE_MOD, false));
        assert!(!is_root_allowed_for_role("effect", ROLE_MOD, false));
        // `/back` is strictly Admin-only (hidden from players & mods); `/wp` is player-accessible (Wilds only).
        assert!(!is_root_allowed_for_role("back", ROLE_PLAYER, false));
        assert!(!is_root_allowed_for_role("BACK", ROLE_PLAYER, false));
        assert!(!is_root_allowed_for_role("back", ROLE_MOD, false));
        assert!(is_root_allowed_for_role("back", ROLE_ADMIN, false));
        assert!(is_root_allowed_for_role("BACK", ROLE_ADMIN, false));
        assert_eq!(required_role_for_mod_root("back", false), ROLE_ADMIN);
        assert!(is_root_allowed_for_role("wp", ROLE_PLAYER, false));
        assert!(is_root_allowed_for_role("WP", ROLE_PLAYER, false));
        assert!(is_root_allowed_for_role("waypoint", ROLE_PLAYER, false));
        assert!(is_root_allowed_for_role("HOME", ROLE_PLAYER, false));

        // Role 4 (Admin): sees everything!
        filter_command_roots_for_role(ROLE_ADMIN, false, &mut roots);
        assert!(roots.iter().any(|r| r == "op"));
        assert!(roots.iter().any(|r| r == "wilds_reset"));
        assert!(roots.iter().any(|r| r == "give_mf"));

        // Role-filtered /help never lists Mod/Admin commands for players
        let help_p0 = render_role_help(ROLE_PLAYER, false, 1)
            .into_iter()
            .chain(render_role_help(ROLE_PLAYER, false, 2))
            .chain(render_role_help(ROLE_PLAYER, false, 3))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(!help_p0.contains("wilds_reset"));
        assert!(!help_p0.contains("give_mf"));
        assert!(!help_p0.contains("set_tier"));
        assert!(help_p0.contains("/visit"));
        assert!(help_p0.contains("/tpa"));
        assert!(is_root_allowed_for_role("discord", ROLE_PLAYER, false));
    }

    #[test]
    fn consent_visit_tpa_ignore_and_expiry_lifecycle() {
        let mut mgr = SocialManager::default();
        let alice = 1u128;
        let bob = 2u128;

        // Consent-only /visit request
        let req = mgr
            .create_visit_request(
                alice,
                "Alice".into(),
                bob,
                "Bob".into(),
                "isl_bob".into(),
                "Usine de Bob".into(),
                100,
            )
            .unwrap();
        assert_eq!(req.island_id, "isl_bob");
        // Cooldown blocks instant spam
        assert!(mgr
            .create_visit_request(
                alice,
                "Alice".into(),
                bob,
                "Bob".into(),
                "isl_bob".into(),
                "Usine de Bob".into(),
                120,
            )
            .is_err());
        // Host accepts -> returns request and clears it
        let accepted = mgr.take_visit_for_host(bob, Some("alice"), 150).unwrap();
        assert_eq!(accepted.requester, alice);
        assert!(mgr.take_visit_for_host(bob, None, 151).is_none());

        // /tpa + expiry after 60s
        let tpa = mgr
            .create_tpa_request(alice, "Alice".into(), bob, "Bob".into(), false, 500)
            .unwrap();
        assert!(!tpa.here);
        let (_, exp_tpa) = mgr.gc_expired(500 + REQUEST_EXPIRY_TICKS + 1);
        assert_eq!(exp_tpa.len(), 1);
        assert!(mgr.take_tpa_for_target(bob, None, 500 + REQUEST_EXPIRY_TICKS + 2).is_none());

        // /ignore blocks whispers, /visit, and /tpa
        assert!(mgr.ignore_player(bob, alice));
        assert!(mgr.is_ignoring(bob, alice));
        assert!(mgr
            .create_tpa_request(alice, "Alice".into(), bob, "Bob".into(), true, 3000)
            .is_err());
        assert!(mgr.unignore_player(bob, alice));
        assert!(!mgr.is_ignoring(bob, alice));

        // /msg + /r tracking
        mgr.record_whisper(alice, bob);
        assert_eq!(mgr.last_whisper_target(bob), Some(alice));

        // Switching island to private cancels all pending /visit requests targeting that island
        mgr.create_visit_request(
            alice,
            "Alice".into(),
            bob,
            "Bob".into(),
            "isl_bob".into(),
            "Usine de Bob".into(),
            4000,
        )
        .unwrap();
        let cancelled = mgr.cancel_visits_for_island("isl_bob");
        assert_eq!(cancelled.len(), 1);
        assert!(mgr.take_visit_for_host(bob, None, 4010).is_none());

        // /coop_join anti-brute-force rate limit (5 failures / 60s)
        for i in 0..COOP_JOIN_MAX_FAILURES {
            assert!(mgr.coop_join_retry_after_secs(alice, 5000 + i as u64).is_none());
            mgr.record_coop_join_failure(alice, 5000 + i as u64);
        }
        assert!(mgr.coop_join_retry_after_secs(alice, 5010).is_some());
        assert!(mgr
            .coop_join_retry_after_secs(alice, 5000 + COOP_JOIN_WINDOW_TICKS + 10)
            .is_none());
    }
}
