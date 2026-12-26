//! `Baf2Engine` role-filtered slash commands registration and execution.

use super::*;

impl Baf2Engine {
    pub(crate) fn hook_replace_vanilla_commands(
        &self,
        _: &mut dyn ServerHost,
        event: &mut ReplaceVanillaCommandsEvent<'_>,
    ) {
        // Take over vanilla social/info roots so BAF2 enforces strict role filtering,
        // live 3-map `/list`, `/ignore`-aware `/msg`/`/w`/`/tell`, and custom `/help` (`ADR-0012`).
        for root in ["help", "list", "msg", "w", "tell", "me"] {
            event.roots.push(root.to_owned());
        }
    }

    pub(crate) fn hook_register_commands(&self, _: &mut dyn ServerHost, event: &mut RegisterCommandsEvent<'_>) {
        let admin_or_sandbox = if self.allow_sandbox {
            community::ROLE_PLAYER
        } else {
            community::ROLE_ADMIN
        };
        event.commands.extend([
            // --- Player / Community Commands (Role 0) ---
            Command::new("home"),
            Command::new("hub"),
            Command::new("spawn"),
            Command::new("wilds"),
            Command::new("wp"),
            Command::new("wp clear"),
            Command::new("wp death"),
            Command::new("wp drop"),
            Command::new("wp star"),
            Command::new("wp pin <kind:word> <x:integer> <y:integer> <z:integer>"),
            Command::new("wp pin <kind:word> <x:integer> <y:integer> <z:integer> <label:text>"),
            Command::new("waypoint"),
            Command::new("waypoint clear"),
            Command::new("waypoint death"),
            Command::new("waypoint drop"),
            Command::new("waypoint star"),
            Command::new("waypoint pin <kind:word> <x:integer> <y:integer> <z:integer>"),
            Command::new("waypoint pin <kind:word> <x:integer> <y:integer> <z:integer> <label:text>"),
            Command::new("is"),
            Command::new("is home"),
            Command::new("is info"),
            Command::new("is members"),
            Command::new("is name <arg:text>"),
            Command::new("is privacy public"),
            Command::new("is privacy private"),
            Command::new("is kick <arg:player_name>"),
            Command::new("is <sub:word>"),
            Command::new("is <sub:word> <arg:text>"),
            Command::new("island"),
            Command::new("island home"),
            Command::new("island info"),
            Command::new("island members"),
            Command::new("island name <arg:text>"),
            Command::new("island privacy public"),
            Command::new("island privacy private"),
            Command::new("island kick <arg:player_name>"),
            Command::new("island <sub:word>"),
            Command::new("island <sub:word> <arg:text>"),
            Command::new("factory"),
            Command::new("islands"),
            Command::new("coop"),
            Command::new("coop_join <code:word>"),
            Command::new("coop_kick <player:player_name>"),
            Command::new("coop_leave"),
            Command::new("visit"),
            Command::new("visit accept"),
            Command::new("visit accept <target:player_name>"),
            Command::new("visit deny"),
            Command::new("visit deny <target:player_name>"),
            Command::new("visit cancel"),
            Command::new("visit kick <target:player_name>"),
            Command::new("visit <arg:player_name>"),
            Command::new("tpa"),
            Command::new("tpa <player:player_name>"),
            Command::new("tpahere"),
            Command::new("tpahere <player:player_name>"),
            Command::new("tpaccept"),
            Command::new("tpaccept <player:player_name>"),
            Command::new("tpdeny"),
            Command::new("tpdeny <player:player_name>"),
            Command::new("tpcancel"),
            Command::new("msg"),
            Command::new("msg <player:player_name> <message:text>"),
            Command::new("w"),
            Command::new("w <player:player_name> <message:text>"),
            Command::new("tell"),
            Command::new("tell <player:player_name> <message:text>"),
            Command::new("r"),
            Command::new("r <message:text>"),
            Command::new("ignore"),
            Command::new("ignore <player:player_name>"),
            Command::new("unignore"),
            Command::new("unignore <player:player_name>"),
            Command::new("list"),
            Command::new("who"),
            Command::new("profile"),
            Command::new("profile <player:player_name>"),
            Command::new("social"),
            Command::new("social <player:player_name>"),
            Command::new("joueur"),
            Command::new("joueur <player:player_name>"),
            Command::new("me <action:text>"),
            Command::new("privacy public"),
            Command::new("privacy private"),
            Command::new("privacy <mode:word>"),
            Command::new("leaderboard"),
            Command::new("claim_recovery"),
            Command::new("trade <player:player_name>"),
            Command::new("trade_accept"),
            Command::new("trade_add <count:integer>"),
            Command::new("trade_confirm"),
            Command::new("trade_cancel"),
            Command::new("achievements"),
            Command::new("succes"),
            Command::new("patchnotes"),
            Command::new("nouveautes"),
            Command::new("couleur"),
            Command::new("couleur pseudo [couleur:text]"),
            Command::new("couleur texte [couleur:text]"),
            Command::new("couleur reset"),
            Command::new("color"),
            Command::new("color pseudo [couleur:text]"),
            Command::new("color texte [couleur:text]"),
            Command::new("color reset"),
            Command::new("step"),
            Command::new("step on"),
            Command::new("step off"),
            Command::new("step <mode:word>"),
            Command::new("rd"),
            Command::new("rd on"),
            Command::new("rd off"),
            Command::new("rd <mode:word>"),
            Command::new("help"),
            Command::new("help <page:integer>"),
            Command::new("discord"),
            Command::new("report <target:player_name> <reason:text>"),
            // --- Staff Commands (Role 2+ / Role 4 via Velocity RBAC SSOT, filtered in player_commands_sent) ---
            Command::new("staff"),
            Command::new("staff on"),
            Command::new("staff off"),
            Command::new("staff <mode:word>"),
            Command::new("fly"),
            Command::new("god"),
            Command::new("vanish"),
            Command::new("speed <tier:integer>"),
            Command::new("sc <message:text>"),
            Command::new("invsee <player:player_name>"),
            Command::new("unstuck <player:player_name>"),
            Command::new("freeze <player:player_name>"),
            Command::new("freeze <player:player_name> <reason:text>"),
            Command::new("unfreeze <player:player_name>"),
            Command::new("summon <player:player_name>"),
            Command::new("admin"),
            Command::new("admin panel"),
            Command::new("admin status"),
            Command::new("admin visit <arg:player_name>"),
            Command::new("admin inspect <arg:word>"),
            Command::new("admin quarantine <arg:word>"),
            Command::new("admin unquarantine <arg:word>"),
            Command::new("admin slowmode <arg:word>"),
            Command::new("admin mute <arg:player_name>"),
            Command::new("admin unmute <arg:player_name>"),
            Command::new("admin kick <arg:player_name>"),
            Command::new("admin ban <arg:player_name>"),
            Command::new("admin alert <arg:text>"),
            Command::new("admin lab"),
            Command::new("admin <sub:word>"),
            Command::new("admin <sub:word> <arg:text>"),
            // --- Admin / Sandbox Commands (Role 4 in prod, gated by effective_permission) ---
            Command::op("back", community::ROLE_ADMIN),
            Command::new("wilds_reset"),
            Command::op("kit", admin_or_sandbox),
            Command::op("fresh", admin_or_sandbox),
            Command::op("all", admin_or_sandbox),
            Command::op("reactor", admin_or_sandbox),
            Command::new("give_mf <item:id>"),
            Command::new("give_mf <item:id> <count:integer>"),
            Command::new("set_tier <tier:integer>"),
        ]);
    }

    /// Server-side Tab-completion (`ask_server` nodes: `player_name`, `id`):
    /// - Strictly hides vanished staff from non-staff players.
    /// - Excludes self on commands that cannot target self (`/tpa`, `/msg`, `/trade`, `/ignore`, `/report`, `/visit`).
    /// - Prioritizes pending incoming requesters for `/tpaccept`, `/tpdeny`, `/visit accept`, `/visit deny`.
    /// - Suggests own Co-op members for `/coop_kick` & `/is kick`, ignored names for `/unignore`,
    ///   and BAF2 item/machine IDs for `/give_mf`.
    pub(crate) fn hook_tab_complete(
        &self,
        host: &mut dyn ServerHost,
        event: &mut mod_api::TabCompleteEvent<'_>,
    ) {
        let Some(player) = host.player(event.player) else {
            return;
        };
        let uuid = player.uuid();
        let host_perm = player.permission_level(&*host).unwrap_or(0);
        let perm = self.staff.effective_permission(uuid, host_perm);
        let viewer_is_staff = perm >= community::ROLE_MOD;

        let raw = event.command.trim_start_matches('/');
        let parts: Vec<&str> = raw.split_whitespace().collect();
        let root = parts.first().map(|s| s.to_ascii_lowercase()).unwrap_or_default();
        if root.is_empty() || !community::is_root_allowed_for_role(&root, perm, self.allow_sandbox) {
            event.suggestions.clear();
            return;
        }
        let sub = parts.get(1).map(|s| s.to_ascii_lowercase()).unwrap_or_default();
        let trailing_space = event.command.ends_with(' ');
        let typed = if trailing_space {
            ""
        } else {
            parts.last().copied().unwrap_or("")
        };
        let typed_low = typed.to_ascii_lowercase();
        let range = (event.range[0], event.range[1]);

        let mut candidates: Vec<String> = Vec::new();
        let mut push_unique = |cand: String| {
            if cand.is_empty() {
                return;
            }
            if !typed_low.is_empty() && !cand.to_ascii_lowercase().starts_with(&typed_low) {
                return;
            }
            if !candidates.iter().any(|c| c.eq_ignore_ascii_case(&cand)) {
                candidates.push(cand);
            }
        };

        // Context-aware completions before general online players
        if matches!(root.as_str(), "tpaccept" | "tpdeny") {
            if let Ok(rt) = self.runtime.try_lock() {
                for name in rt.social.pending_tpa_senders_for(uuid, rt.tick) {
                    push_unique(name);
                }
            }
        } else if root == "visit" && matches!(sub.as_str(), "accept" | "deny") {
            if let Ok(rt) = self.runtime.try_lock() {
                for name in rt.social.pending_visit_requesters_for(uuid, rt.tick) {
                    push_unique(name);
                }
            }
        } else if root == "unignore" {
            let uuid_str = format_uuid_dashed(uuid);
            if let Some(db) = shared_world_db()
                && let Ok(names) = db.list_player_ignore_names(&uuid_str)
            {
                for name in names {
                    push_unique(name);
                }
            }
        } else if root == "coop_kick" || (matches!(root.as_str(), "is" | "island") && sub == "kick") {
            let uuid_str = format_uuid_dashed(uuid);
            if let Some(db) = shared_world_db()
                && let Ok(Some(isl)) = db.find_primary_island_for_player(&uuid_str)
            {
                for m in db.list_island_members(&isl.island_id).unwrap_or_default() {
                    if m.player_uuid != uuid_str {
                        push_unique(m.display_name);
                    }
                }
            }
        } else if matches!(root.as_str(), "give_mf" | "give_baf2") {
            let mut item_ids: Vec<&str> = horizon_baf2_proto::BENCH_RECIPES.iter().map(|r| r.output_item).collect();
            item_ids.extend([
                "baf2:conveyor_belt",
                "baf2:homestead_core",
                "baf2:wrench",
                "baf2:nova_wrench",
                "baf2:recall_beacon",
                "baf2:ore_lens",
                "baf2:sky_pack",
                "baf2:pocket_terminal",
            ]);
            item_ids.sort_unstable();
            item_ids.dedup();
            for id in item_ids {
                let short = id.strip_prefix("baf2:").unwrap_or(id);
                if typed_low.starts_with("baf2:") {
                    push_unique(id.to_owned());
                } else {
                    push_unique(short.to_owned());
                }
            }
            event.suggestions.clear();
            for cand in candidates.into_iter().take(40) {
                event.suggestions.push(mod_api::Suggestion::new(range, cand));
            }
            return;
        }

        let exclude_self = matches!(
            root.as_str(),
            "tpa" | "tpahere" | "msg" | "w" | "tell" | "trade" | "ignore" | "report" | "visit" | "coop_kick"
        );
        let mut online_names: Vec<String> = host
            .players()
            .server_players()
            .into_iter()
            .filter_map(|p| {
                if exclude_self && p.uuid() == uuid {
                    return None;
                }
                if !viewer_is_staff && self.staff.is_vanished(p.uuid()) {
                    return None;
                }
                p.name(&*host)
            })
            .collect();
        online_names.sort_by_key(|a| a.to_ascii_lowercase());
        for name in online_names {
            push_unique(name);
        }

        // Replace vanilla suggestions so vanished staff can never slip through
        event.suggestions.clear();
        for cand in candidates.into_iter().take(40) {
            event.suggestions.push(mod_api::Suggestion::new(range, cand));
        }
    }

    pub(crate) fn hook_player_commands_sent(
        &self,
        host: &mut dyn ServerHost,
        event: &mut PlayerCommandsSentEvent<'_>,
    ) {
        let host_perm = host
            .player(event.player)
            .and_then(|p| p.permission_level(&*host))
            .unwrap_or(0);
        let perm = self.staff.effective_permission(event.player, host_perm);
        community::filter_command_roots_for_role(perm, self.allow_sandbox, event.names);
    }

    pub(crate) fn hook_player_command(
        &self,
        host: &mut dyn ServerHost,
        event: &mut PlayerCommandEvent<'_>,
    ) -> Flow {
        let Some(player) = host.player(event.player) else {
            return Flow::Continue;
        };
        let host_perm = player.permission_level(&*host).unwrap_or(0);
        let perm = self.staff.effective_permission(player.uuid(), host_perm);
        let root = event
            .command
            .trim()
            .trim_start_matches('/')
            .split_whitespace()
            .next()
            .unwrap_or("");
        let root_low = root.to_ascii_lowercase();
        if !root_low.is_empty()
            && !community::is_root_allowed_for_role(&root_low, perm, self.allow_sandbox)
        {
            let _ = player.tell(
                host,
                Text::literal(format!("Commande inconnue ou non autorisée : /{root}")),
            );
            return Flow::Cancel;
        }
        if self.staff.is_player_frozen(player.uuid()).is_some()
            && matches!(
                root_low.as_str(),
                "home"
                    | "hub"
                    | "spawn"
                    | "wilds"
                    | "back"
                    | "visit"
                    | "tpa"
                    | "tpahere"
                    | "tpaccept"
                    | "is"
                    | "island"
            )
        {
            let _ = player.tell(
                host,
                Text::literal("[Staff] Vous êtes gelé : toute téléportation est bloquée jusqu'à la fin de la vérification."),
            );
            return Flow::Cancel;
        }
        Flow::Continue
    }

    pub(crate) fn hook_run_mod_command(
        &self,
        host: &mut dyn ServerHost,
        event: &mut RunModCommandEvent<'_>,
    ) -> Flow {
        let first = event
            .command
            .literals
            .first()
            .map(String::as_str)
            .unwrap_or("");
        // P0-26: Allow dedicated server Console / RCON to invoke ops mod commands (`wilds_reset`, `list`, `islands`).
        if let CommandSource::Console { .. } = event.source {
            match first {
                "wilds_reset" => {
                    let mut rt = self.runtime.lock().unwrap();
                    let tick = rt.tick;
                    let triggered = shared_world_db().is_some_and(|db| {
                        rt.wilds
                            .as_mut()
                            .is_some_and(|w| w.trigger_reset(host, db, tick))
                    });
                    log::info!(
                        "[Console /wilds_reset] {}",
                        if triggered {
                            "Régénération ping-pong lancée."
                        } else {
                            "Une régénération est déjà en cours."
                        }
                    );
                    return Flow::Cancel;
                }
                "list" | "who" => {
                    let online = host.players().server_players();
                    let mut entries: Vec<String> = online
                        .iter()
                        .map(|&p| {
                            let pname = p.name(&*host).unwrap_or_else(|| "Engineer".into());
                            let dim = player_dim_id(&*host, p);
                            format!("{pname} ({})", map_display_name(&dim))
                        })
                        .collect();
                    entries.sort();
                    log::info!("[Console /list · {}] {}", entries.len(), entries.join(", "));
                    return Flow::Cancel;
                }
                "islands" => {
                    let active = self.runtime.lock().unwrap().slots.active_count();
                    log::info!("[Console /islands] {active} île(s) active(s) chargée(s).");
                    return Flow::Cancel;
                }
                _ => return Flow::Continue,
            }
        }
        let CommandSource::Player { player, .. } = event.source else {
            return Flow::Continue;
        };
        let player = *player;
        let uuid = player.uuid();
        let host_perm = player.permission_level(&*host).unwrap_or(0);
        let perm = self.staff.effective_permission(uuid, host_perm);
        let Some(level) = host.level("minecraft:overworld") else {
            return Flow::Continue;
        };
        let required_role = community::required_role_for_mod_root(first, self.allow_sandbox);
        if perm < required_role {
            let _ = player.tell(
                host,
                Text::literal(format!("Commande inconnue ou non autorisée : /{first}")),
            );
            return Flow::Cancel;
        }
        let may_scramble = perm >= community::ROLE_MOD;
        match first {
            "home" => {
                let mut rt = self.runtime.lock().unwrap();
                self.request_return_home(host, level, &mut rt, player);
                Flow::Cancel
            }
            "hub" | "spawn" => {
                let mut rt = self.runtime.lock().unwrap();
                self.request_teleport_hub(host, level, &mut rt, player);
                Flow::Cancel
            }
            "help" => {
                let page = match event.command.argument("page") {
                    Some(CommandArgumentValue::Integer(n)) => (*n).max(1) as usize,
                    _ => 1,
                };
                for line in community::render_role_help(perm, self.allow_sandbox, page) {
                    let _ = player.tell(host, Text::literal(line));
                }
                Flow::Cancel
            }
            "discord" => {
                let _ = player.tell(
                    host,
                    Text::literal(
                        "[Discord] Rejoignez la communauté officielle Minefactory : https://discord.gg/CSyzd2wRBZ",
                    ),
                );
                Flow::Cancel
            }
            "achievements" | "succes" => {
                let mut rt = self.runtime.lock().unwrap();
                let count = rt
                    .player_achievements
                    .get(&uuid)
                    .map(|s| s.len())
                    .unwrap_or(0);
                let _ = player.tell(
                    host,
                    Text::literal(format!(
                        "[Succès] {count}/{} succès Minefactory débloqués (touche [L] pour ouvrir).",
                        BAF2_ACHIEVEMENTS.len()
                    )),
                );
                self.handle_ui_action(host, level, &mut rt, uuid, UiAction::OpenAchievements);
                Flow::Cancel
            }
            "patchnotes" | "nouveautes" => {
                let mut rt = self.runtime.lock().unwrap();
                if let Some(note) = latest_patch_note() {
                    rt.patch_note_hinted.insert(uuid);
                    if let Some(db) = shared_world_db() {
                        let _ = db.set_last_seen_patch_note_id(&format_uuid_dashed(uuid), note.id);
                    }
                }
                let [ox, oy, oz] = rt.slot_for_player(uuid).anchor();
                open_modal_for_player(
                    host,
                    level,
                    &mut rt,
                    player,
                    ModalKind::PatchNotes,
                    [ox, oy + 1, oz],
                    "",
                    "",
                    false,
                );
                Flow::Cancel
            }
            "list" | "who" => {
                let online = host.players().server_players();
                let show_maps = perm >= community::ROLE_MOD;
                let mut entries: Vec<(String, Option<String>)> = Vec::with_capacity(online.len());
                for p in &online {
                    if !show_maps && self.staff.is_vanished(p.uuid()) {
                        continue;
                    }
                    let pname = p.name(&*host).unwrap_or_else(|| "Engineer".into());
                    let map_opt = show_maps.then(|| {
                        let dim = player_dim_id(&*host, *p);
                        map_display_name(&dim).to_owned()
                    });
                    entries.push((pname, map_opt));
                }
                entries.sort_by_key(|a| a.0.to_ascii_lowercase());
                let _ = player.tell(host, chat_text::online_list_line(&entries));
                Flow::Cancel
            }
            "profile" | "social" | "joueur" => {
                let target_name = match event.command.argument("player") {
                    Some(CommandArgumentValue::String(w)) => w.trim().to_owned(),
                    _ => player.name(&*host).unwrap_or_else(|| "Engineer".into()),
                };
                let mut rt = self.runtime.lock().unwrap();
                self.open_player_profile_modal(host, level, &mut rt, player, &target_name);
                Flow::Cancel
            }
            "me" => {
                let action = match event.command.argument("action") {
                    Some(CommandArgumentValue::String(s)) => s.trim().to_owned(),
                    _ => String::new(),
                };
                if !action.is_empty() {
                    let pname = player.name(&*host).unwrap_or_else(|| "Engineer".into());
                    let role = self.staff.effective_role(uuid, host_perm);
                    let said = chat_text::strip_codes(&action);
                    if said.trim().is_empty() {
                        return Flow::Cancel;
                    }
                    let decision = self.staff.inner.lock().ok().map(|mut g| {
                        let muted = g.muted_until.get(&uuid).copied();
                        let slowmode = g.runtime_config.chat_slowmode_secs;
                        g.chat_mod.evaluate_message(
                            uuid,
                            &pname,
                            role,
                            muted,
                            slowmode,
                            &said,
                            world_db::unix_now(),
                        )
                    });
                    if let Some(crate::chat_mod::ChatDecision::Block { reason, .. }) = decision {
                        let _ = player.tell(host, Text::literal(reason));
                        return Flow::Cancel;
                    }
                    let clipped: String = action.chars().take(180).collect();
                    let online = host.players().server_players();
                    let rt = self.runtime.lock().unwrap();
                    let line = chat_text::action_line(&pname, &clipped, may_scramble);
                    for p in online {
                        if !rt.social.is_ignoring(p.uuid(), uuid) {
                            let _ = p.tell(host, line.clone());
                        }
                    }
                }
                Flow::Cancel
            }
            "msg" | "w" | "tell" => {
                let role = self.staff.effective_role(uuid, host_perm);
                if !role.is_staff() {
                    let now = world_db::unix_now();
                    let is_muted = self.staff.inner.lock().ok().is_some_and(|g| {
                        g.muted_until
                            .get(&uuid)
                            .is_some_and(|opt| opt.is_none_or(|until| until > now))
                    });
                    if is_muted {
                        let _ = player.tell(
                            host,
                            Text::literal("[Modération] Vous êtes actuellement muet (MP désactivés)."),
                        );
                        return Flow::Cancel;
                    }
                }
                let target_name = match event.command.argument("player") {
                    Some(CommandArgumentValue::String(w)) => w.trim().to_owned(),
                    _ => String::new(),
                };
                let body = match event.command.argument("message") {
                    Some(CommandArgumentValue::String(s)) => s.trim().to_owned(),
                    _ => String::new(),
                };
                if target_name.is_empty() || body.is_empty() {
                    let _ = player.tell(host, Text::literal("Usage : /msg <joueur> <message>"));
                    return Flow::Cancel;
                }
                let target_opt = host.players().server_players().into_iter().find(|&p| {
                    p.name(&*host)
                        .is_some_and(|n| n.eq_ignore_ascii_case(&target_name))
                });
                let Some(target_p) = target_opt else {
                    let _ = player.tell(
                        host,
                        Text::literal(format!("[MP] Joueur '{target_name}' hors ligne.")),
                    );
                    return Flow::Cancel;
                };
                if target_p.uuid() == uuid {
                    let _ = player.tell(host, Text::literal("[MP] Vous ne pouvez pas vous envoyer de MP."));
                    return Flow::Cancel;
                }
                let tname = target_p.name(&*host).unwrap_or(target_name);
                let fname = player.name(&*host).unwrap_or_else(|| "Engineer".into());
                let clipped: String = body.chars().take(220).collect();
                let mut rt = self.runtime.lock().unwrap();
                if rt.social.is_ignoring(target_p.uuid(), uuid) {
                    let _ = player.tell(
                        host,
                        Text::literal(format!("[MP] {tname} ne reçoit pas vos messages privés.")),
                    );
                    return Flow::Cancel;
                }
                rt.social.record_whisper(uuid, target_p.uuid());
                let sent = chat_text::whisper_line(false, &tname, &fname, &clipped, may_scramble);
                let _ = player.tell(host, sent);
                let received = chat_text::whisper_line(true, &fname, &fname, &clipped, may_scramble);
                let _ = target_p.tell(host, received);
                let _ = target_p.play_sound(
                    host,
                    "minecraft:entity.experience_orb.pickup",
                    SoundSource::Players,
                    0.45,
                    1.35,
                );
                Flow::Cancel
            }
            "r" => {
                let role = self.staff.effective_role(uuid, host_perm);
                if !role.is_staff() {
                    let now = world_db::unix_now();
                    let is_muted = self.staff.inner.lock().ok().is_some_and(|g| {
                        g.muted_until
                            .get(&uuid)
                            .is_some_and(|opt| opt.is_none_or(|until| until > now))
                    });
                    if is_muted {
                        let _ = player.tell(
                            host,
                            Text::literal("[Modération] Vous êtes actuellement muet (MP désactivés)."),
                        );
                        return Flow::Cancel;
                    }
                }
                let body = match event.command.argument("message") {
                    Some(CommandArgumentValue::String(s)) => s.trim().to_owned(),
                    _ => String::new(),
                };
                if body.is_empty() {
                    let _ = player.tell(host, Text::literal("Usage : /r <message>"));
                    return Flow::Cancel;
                }
                let peer_opt = self.runtime.lock().unwrap().social.last_whisper_target(uuid);
                let Some(peer_uuid) = peer_opt else {
                    let _ = player.tell(host, Text::literal("[MP] Aucun correspondant récent à qui répondre."));
                    return Flow::Cancel;
                };
                let Some(target_p) = host.player(peer_uuid) else {
                    let _ = player.tell(host, Text::literal("[MP] Votre dernier correspondant est hors ligne."));
                    return Flow::Cancel;
                };
                let tname = target_p.name(&*host).unwrap_or_else(|| "Engineer".into());
                let fname = player.name(&*host).unwrap_or_else(|| "Engineer".into());
                let clipped: String = body.chars().take(220).collect();
                let mut rt = self.runtime.lock().unwrap();
                if rt.social.is_ignoring(peer_uuid, uuid) {
                    let _ = player.tell(
                        host,
                        Text::literal(format!("[MP] {tname} ne reçoit pas vos messages privés.")),
                    );
                    return Flow::Cancel;
                }
                rt.social.record_whisper(uuid, peer_uuid);
                let sent = chat_text::whisper_line(false, &tname, &fname, &clipped, may_scramble);
                let _ = player.tell(host, sent);
                let received = chat_text::whisper_line(true, &fname, &fname, &clipped, may_scramble);
                let _ = target_p.tell(host, received);
                let _ = target_p.play_sound(
                    host,
                    "minecraft:entity.experience_orb.pickup",
                    SoundSource::Players,
                    0.45,
                    1.35,
                );
                Flow::Cancel
            }
            "ignore" => {
                let target_name = match event.command.argument("player") {
                    Some(CommandArgumentValue::String(w)) => w.trim().to_owned(),
                    _ => String::new(),
                };
                let target_opt = host.players().server_players().into_iter().find(|&p| {
                    p.name(&*host)
                        .is_some_and(|n| n.eq_ignore_ascii_case(&target_name))
                });
                let Some(target_p) = target_opt else {
                    let _ = player.tell(
                        host,
                        Text::literal(format!("[Social] Joueur '{target_name}' hors ligne.")),
                    );
                    return Flow::Cancel;
                };
                let tname = target_p.name(&*host).unwrap_or(target_name);
                let added = self
                    .runtime
                    .lock()
                    .unwrap()
                    .social
                    .ignore_player(uuid, target_p.uuid());
                if added && let Some(db) = shared_world_db() {
                    let _ = db.add_player_ignore(
                        &format_uuid_dashed(uuid),
                        &format_uuid_dashed(target_p.uuid()),
                        &tname,
                    );
                }
                let _ = player.tell(
                    host,
                    Text::literal(if added {
                        format!("[Social] {tname} est désormais ignoré (chat, MP, /trade, /tpa, /visit bloqués).")
                    } else {
                        format!("[Social] Impossible d'ignorer {tname} (ou déjà ignoré).")
                    }),
                );
                Flow::Cancel
            }
            "unignore" => {
                let target_name = match event.command.argument("player") {
                    Some(CommandArgumentValue::String(w)) => w.trim().to_owned(),
                    _ => String::new(),
                };
                let target_opt = host.players().server_players().into_iter().find(|&p| {
                    p.name(&*host)
                        .is_some_and(|n| n.eq_ignore_ascii_case(&target_name))
                });
                let mut removed = false;
                let mut display_target = target_name.clone();
                if let Some(target_p) = target_opt {
                    display_target = target_p.name(&*host).unwrap_or_else(|| target_name.clone());
                    removed |= self
                        .runtime
                        .lock()
                        .unwrap()
                        .social
                        .unignore_player(uuid, target_p.uuid());
                }
                if let Some(db) = shared_world_db()
                    && let Ok(Some(removed_uuid)) =
                        db.remove_player_ignore_by_name(&format_uuid_dashed(uuid), &display_target)
                {
                    removed = true;
                    if let Some(rem_u128) = parse_uuid_dashed(&removed_uuid) {
                        self.runtime
                            .lock()
                            .unwrap()
                            .social
                            .unignore_player(uuid, rem_u128);
                    }
                }
                let _ = player.tell(
                    host,
                    Text::literal(if removed {
                        format!("[Social] {display_target} n'est plus ignoré.")
                    } else {
                        format!("[Social] {display_target} n'était pas dans votre liste d'ignorés.")
                    }),
                );
                Flow::Cancel
            }
            "tpa" | "tpahere" => {
                let here = first == "tpahere";
                let target_name = match event.command.argument("player") {
                    Some(CommandArgumentValue::String(w)) => w.trim().to_owned(),
                    _ => String::new(),
                };
                if target_name.is_empty() {
                    let _ = player.tell(
                        host,
                        Text::literal(if here {
                            "[TPA] Usage : /tpahere <joueur>"
                        } else {
                            "[TPA] Usage : /tpa <joueur>"
                        }),
                    );
                    return Flow::Cancel;
                }
                let mut rt = self.runtime.lock().unwrap();
                self.social_send_tpa(host, level, &mut rt, player, &target_name, here);
                Flow::Cancel
            }
            "tpaccept" => {
                let filter = match event.command.argument("player") {
                    Some(CommandArgumentValue::String(w)) => Some(w.clone()),
                    _ => None,
                };
                let mut rt = self.runtime.lock().unwrap();
                if check_pvp_combat_locked(host, level, &mut rt, player) {
                    return Flow::Cancel;
                }
                let tick = rt.tick;
                let Some(req) = rt.social.take_tpa_for_target(uuid, filter.as_deref(), tick) else {
                    let _ = player.tell(host, Text::literal("[TPA] Aucune demande de téléportation en attente."));
                    return Flow::Cancel;
                };
                let Some(sender_p) = host.player(req.sender) else {
                    let _ = player.tell(
                        host,
                        Text::literal(format!("[TPA] {} est désormais hors ligne.", req.sender_name)),
                    );
                    return Flow::Cancel;
                };
                if check_pvp_combat_locked(host, level, &mut rt, sender_p) {
                    let _ = player.tell(
                        host,
                        Text::literal(format!("[TPA] {} est actuellement en combat PvP.", req.sender_name)),
                    );
                    return Flow::Cancel;
                }
                let (traveler, anchor) = if req.here {
                    (player, sender_p)
                } else {
                    (sender_p, player)
                };
                let dest_dim = player_dim_id(&*host, anchor);
                let dest_pos = EntityRef::from(anchor).position(&*host).unwrap_or(HOME_POS);
                let dest_bpos = [dest_pos[0].floor() as i32, dest_pos[1].floor() as i32, dest_pos[2].floor() as i32];
                let trav_dim = player_dim_id(&*host, traveler);
                let trav_pos = EntityRef::from(traveler).position(&*host).unwrap_or(HOME_POS);
                let trav_bpos = [trav_pos[0].floor() as i32, trav_pos[1].floor() as i32, trav_pos[2].floor() as i32];
                if multiplayer::is_pvp_allowed_in(&dest_dim, dest_bpos, rt.wilds_seed())
                    || multiplayer::is_pvp_allowed_in(&trav_dim, trav_bpos, rt.wilds_seed())
                    || dest_dim == DIM_WILDS_TRANSIT
                    || trav_dim == DIM_WILDS_TRANSIT
                {
                    let _ = player.tell(
                        host,
                        Text::literal("[TPA] Annulé : /tpa est interdit en zone PvP Wilds ou Transit."),
                    );
                    let _ = sender_p.tell(
                        host,
                        Text::literal("[TPA] Annulé : /tpa est interdit en zone PvP Wilds ou Transit."),
                    );
                    return Flow::Cancel;
                }
                // P0-25: On `DIM_ISLANDS`, verify target slot is strictly active, respects `/privacy private`
                // for non-members, and has safe solid footing (anti-void-trap)!
                if dest_dim == DIM_ISLANDS {
                    let dest_slot = SlotCoord::from_world_xz(dest_bpos[0], dest_bpos[2]);
                    if !rt.slots.is_slot_strictly_active(dest_slot) {
                        let _ = player.tell(
                            host,
                            Text::literal("[TPA] Annulé : la destination est hors d'une île active."),
                        );
                        return Flow::Cancel;
                    }
                    if let (Some(dest_isl_id), Some(db)) =
                        (rt.slots.island_at_slot(dest_slot), shared_world_db())
                    {
                        let trav_uuid_str = format_uuid_dashed(traveler.uuid());
                        let is_member = db
                            .get_member_role(dest_isl_id, &trav_uuid_str)
                            .ok()
                            .flatten()
                            .is_some();
                        let allows_vis = db
                            .find_island_by_id(dest_isl_id)
                            .ok()
                            .flatten()
                            .is_some_and(|isl| isl.allow_visitors);
                        if !is_member && !allows_vis {
                            let _ = player.tell(
                                host,
                                Text::literal("[TPA] Annulé : l'île de destination est en mode Privé."),
                            );
                            let _ = sender_p.tell(
                                host,
                                Text::literal("[TPA] Annulé : l'île de destination est en mode Privé."),
                            );
                            return Flow::Cancel;
                        }
                    }
                    if dest_pos[1] < f64::from(horizon_baf2_proto::ISLAND_BUILD_MIN_Y) {
                        let _ = player.tell(
                            host,
                            Text::literal("[TPA] Annulé : position de destination dangereuse (vide)."),
                        );
                        return Flow::Cancel;
                    }
                }
                let has_safe_floor = host.level(&dest_dim).is_some_and(|dlvl| {
                    (1..=3).any(|dy| {
                        dlvl.block(&*host, [dest_bpos[0], dest_bpos[1] - dy, dest_bpos[2]])
                            .is_some_and(|k| player_location::is_safe_floor_block(&k.id(&*host)))
                    })
                });
                if !has_safe_floor {
                    let _ = player.tell(
                        host,
                        Text::literal("[TPA] Annulé : le joueur cible n'est pas sur un sol sûr."),
                    );
                    let _ = sender_p.tell(
                        host,
                        Text::literal("[TPA] Annulé : le point de téléportation n'a pas de sol sûr."),
                    );
                    return Flow::Cancel;
                }
                if is_wilds_dimension(&dest_dim)
                    && check_wilds_entry_cooldown(host, level, &mut rt, traveler)
                {
                    return Flow::Cancel;
                }
                self.record_back_location(&*host, &mut rt, traveler, false);
                host.close_menu(traveler.uuid());
                rt.open_modals.remove(&traveler.uuid());
                rt.open_machine_pos.remove(&traveler.uuid());
                rt.extraction_channels.remove(&traveler.uuid());
                if let Some(w) = rt.wilds.as_mut() {
                    w.remove_transit_player(traveler.uuid());
                    w.grant_sky_drop_immunity(traveler.uuid(), tick);
                }
                let _ = EntityRef::from(traveler).teleport_to_level(host, &dest_dim, dest_pos, None);
                let _ = traveler.set_velocity(host, [0.0, 0.0, 0.0]);
                apply_dynamic_view_distance(host, &rt, traveler, &dest_dim);
                play_oneshot(host, level, &mut rt, traveler, "baf2:teleport_whoosh", 0.75, 1.1);
                grant_modded_achievement(host, level, &mut rt, player, "baf2:first_tpa");
                grant_modded_achievement(host, level, &mut rt, sender_p, "baf2:first_tpa");
                let _ = player.tell(host, Text::literal(format!("[TPA] Téléportation acceptée ({}).", req.sender_name)));
                let _ = sender_p.tell(host, Text::literal(format!("[TPA] {} a accepté votre demande !", req.target_name)));
                push_hud_sync(host, level, &mut rt, player);
                push_hud_sync(host, level, &mut rt, sender_p);
                Flow::Cancel
            }
            "tpdeny" => {
                let filter = match event.command.argument("player") {
                    Some(CommandArgumentValue::String(w)) => Some(w.clone()),
                    _ => None,
                };
                let mut rt = self.runtime.lock().unwrap();
                let tick = rt.tick;
                if let Some(req) = rt.social.take_tpa_for_target(uuid, filter.as_deref(), tick) {
                    let _ = player.tell(host, Text::literal(format!("[TPA] Demande de {} refusée.", req.sender_name)));
                    if let Some(sp) = host.player(req.sender) {
                        let _ = sp.tell(host, Text::literal(format!("[TPA] {} a refusé votre demande.", req.target_name)));
                    }
                } else {
                    let _ = player.tell(host, Text::literal("[TPA] Aucune demande de téléportation en attente."));
                }
                Flow::Cancel
            }
            "tpcancel" => {
                let cancelled = self.runtime.lock().unwrap().social.cancel_tpa_from(uuid);
                if cancelled.is_empty() {
                    let _ = player.tell(host, Text::literal("[TPA] Aucune demande sortante active."));
                } else {
                    for req in &cancelled {
                        if let Some(tp) = host.player(req.target) {
                            let _ = tp.tell(host, Text::literal(format!("[TPA] {} a annulé sa demande.", req.sender_name)));
                        }
                    }
                    let _ = player.tell(host, Text::literal("[TPA] Demande(s) annulée(s)."));
                }
                Flow::Cancel
            }
            "is" | "island" => {
                let sub = event
                    .command
                    .literals
                    .get(1)
                    .map(|w| w.trim().to_ascii_lowercase())
                    .or_else(|| match event.command.argument("sub") {
                        Some(CommandArgumentValue::String(w)) => Some(w.trim().to_ascii_lowercase()),
                        _ => None,
                    })
                    .unwrap_or_else(|| "home".to_owned());
                let arg = event
                    .command
                    .literals
                    .get(2)
                    .map(|w| w.trim().to_owned())
                    .or_else(|| match event.command.argument("arg") {
                        Some(CommandArgumentValue::String(s)) => Some(s.trim().to_owned()),
                        _ => None,
                    })
                    .unwrap_or_default();
                match sub.as_str() {
                    "home" | "go" => {
                        let mut rt = self.runtime.lock().unwrap();
                        self.request_return_home(host, level, &mut rt, player);
                    }
                    "info" => {
                        let rt = self.runtime.lock().unwrap();
                        let slot = rt.slot_for_player(uuid);
                        let prog = rt.player_progress(uuid);
                        let (m, b) = count_machines_and_belts_for_slot(&rt, slot);
                        let diam = island_diameter_for_tier(prog.core_tier.max(1));
                        let _ = player.tell(
                            host,
                            Text::literal(format!(
                                "[Île] Slot ({},{}) · Tier {} ({diam}x{diam}) · Énergie {:.0}/{:.0} E · Machines {m} · Convoyeurs {b}",
                                slot.x,
                                slot.z,
                                tier_short_code(prog.core_tier.max(1)),
                                slot_power_get(&rt, slot),
                                power_capacity_for_slot(&rt, slot)
                            )),
                        );
                    }
                    "members" => {
                        let uuid_str = format_uuid_dashed(uuid);
                        if let Some(db) = shared_world_db()
                            && let Ok(Some(isl)) = db.find_primary_island_for_player(&uuid_str)
                        {
                            let members = db.list_island_members(&isl.island_id).unwrap_or_default();
                            let names: Vec<String> = members
                                .iter()
                                .map(|m| format!("{} ({})", m.display_name, m.role.as_str()))
                                .collect();
                            let _ = player.tell(
                                host,
                                Text::literal(format!(
                                    "[Île] {} · Visites: {} · Membres: {}",
                                    isl.name,
                                    if isl.allow_visitors { "Sur demande" } else { "Privée" },
                                    names.join(", ")
                                )),
                            );
                        }
                    }
                    "name" | "rename" => {
                        let uuid_str = format_uuid_dashed(uuid);
                        if let Some(db) = shared_world_db()
                            && let Ok(Some(isl)) = db.find_primary_island_for_player(&uuid_str)
                        {
                            match db.rename_island(&isl.island_id, &uuid_str, &arg) {
                                Ok(true) => {
                                    let _ = player.tell(
                                        host,
                                        Text::literal(format!("[Île] Renommée en « {arg} ».")),
                                    );
                                }
                                Ok(false) => {
                                    let _ = player.tell(
                                        host,
                                        Text::literal("[Île] Seul le propriétaire peut renommer l'île."),
                                    );
                                }
                                Err(e) => {
                                    let _ = player.tell(host, Text::literal(format!("[Île] {e}")));
                                }
                            }
                        }
                    }
                    "privacy" => {
                        let allow = matches!(arg.to_ascii_lowercase().as_str(), "public" | "open" | "on");
                        let uuid_str = format_uuid_dashed(uuid);
                        if let Some(db) = shared_world_db()
                            && let Ok(Some(isl)) = db.find_primary_island_for_player(&uuid_str)
                        {
                            match db.set_island_allow_visitors(&isl.island_id, &uuid_str, allow) {
                                Ok(true) => {
                                    if !allow {
                                        let cancelled = self
                                            .runtime
                                            .lock()
                                            .unwrap()
                                            .social
                                            .cancel_visits_for_island(&isl.island_id);
                                        for req in cancelled {
                                            if let Some(rp) = host.player(req.requester) {
                                                let _ = rp.tell(
                                                    host,
                                                    Text::literal(format!(
                                                        "[Visite] {} est passée en mode Privé : demande annulée.",
                                                        req.island_name
                                                    )),
                                                );
                                            }
                                        }
                                    }
                                    let _ = player.tell(
                                        host,
                                        Text::literal(if allow {
                                            "[Île] Demandes de visite activées (/visit accept requis)."
                                        } else {
                                            "[Île] Île passée en mode Privé (demandes de visite bloquées)."
                                        }),
                                    );
                                }
                                Ok(false) => {
                                    let _ = player.tell(
                                        host,
                                        Text::literal("[Île] Seul le propriétaire peut modifier la confidentialité de l'île."),
                                    );
                                }
                                Err(e) => {
                                    let _ = player.tell(host, Text::literal(format!("[Île] {e}")));
                                }
                            }
                        }
                    }
                    "kick" => {
                        self.kick_visitor_from_island(host, level, player, &arg);
                    }
                    _ => {
                        let _ = player.tell(
                            host,
                            Text::literal("[Île] Usage : /is [home | info | members | name <nom> | kick <joueur> | privacy <public|private>]"),
                        );
                    }
                }
                Flow::Cancel
            }
            "wilds_reset" => {
                let mut rt = self.runtime.lock().unwrap();
                let tick = rt.tick;
                let triggered = shared_world_db().is_some_and(|db| {
                    rt.wilds
                        .as_mut()
                        .is_some_and(|w| w.trigger_reset(host, db, tick))
                });
                let _ = player.tell(
                    host,
                    Text::literal(if triggered {
                        "[Wilds] Régénération ping-pong lancée (scène de transit 3.5 s) !"
                    } else {
                        "[Wilds] Une régénération est déjà en cours."
                    }),
                );
                Flow::Cancel
            }
            "fresh" => {
                let mut rt = self.runtime.lock().unwrap();
                self.handle_ui_action(
                    host,
                    level,
                    &mut rt,
                    uuid,
                    UiAction::SwitchIsland {
                        index: world_gen::FRESH_ISLAND_INDEX,
                    },
                );
                Flow::Cancel
            }
            "all" => {
                if !self.allow_sandbox {
                    let mut rt = self.runtime.lock().unwrap();
                    set_toast(
                        &mut rt,
                        uuid,
                        "Île ALL Sandbox désactivée en production (play.minefactory.fr)",
                    );
                    push_hud_sync(host, level, &mut rt, player);
                    return Flow::Cancel;
                }
                let mut rt = self.runtime.lock().unwrap();
                self.handle_ui_action(
                    host,
                    level,
                    &mut rt,
                    uuid,
                    UiAction::SwitchIsland {
                        index: world_gen::ALL_SANDBOX_ISLAND_INDEX,
                    },
                );
                Flow::Cancel
            }
            "reactor" => {
                if !self.allow_sandbox {
                    let mut rt = self.runtime.lock().unwrap();
                    set_toast(
                        &mut rt,
                        uuid,
                        "Téléportation réacteur Sandbox désactivée en production",
                    );
                    push_hud_sync(host, level, &mut rt, player);
                    return Flow::Cancel;
                }
                let mut rt = self.runtime.lock().unwrap();
                rt.player_island.insert(uuid, world_gen::ALL_SANDBOX_ISLAND_INDEX);
                let [rx, ry, rz] = world_gen::all_sandbox_reactor_anchor();
                // Teleport cleanly facing South straight at the 10x11x10 Nuclear Reactor & its Coolant Port!
                EntityRef::from(player).teleport_to(
                    host,
                    [(rx + 5) as f64 + 0.5, ry as f64 + 0.5, (rz - 4) as f64 + 0.3],
                    Some([0.0, 5.0]),
                );
                player.set_velocity(host, [0.0, 0.0, 0.0]);
                play_oneshot(host, level, &mut rt, player, "baf2:teleport_whoosh", 0.78, 1.05);
                set_toast(&mut rt, uuid, "10x11x10 Nuclear Reactor — Right-click chassis to open UI!");
                push_hud_sync(host, level, &mut rt, player);
                Flow::Cancel
            }
            "coop" => {
                let mut rt = self.runtime.lock().unwrap();
                self.social_create_coop_invite(host, level, &mut rt, player);
                Flow::Cancel
            }
            "coop_join" => {
                let code = match event.command.argument("code") {
                    Some(CommandArgumentValue::String(w)) => w.clone(),
                    _ => String::new(),
                };
                {
                    let mut rt = self.runtime.lock().unwrap();
                    if check_pvp_combat_locked(host, level, &mut rt, player) {
                        return Flow::Cancel;
                    }
                    let tick = rt.tick;
                    if let Some(retry_secs) = rt.social.coop_join_retry_after_secs(uuid, tick) {
                        let _ = player.tell(
                            host,
                            Text::literal(format!(
                                "[Co-op] Trop de tentatives invalides — réessayez dans {retry_secs}s."
                            )),
                        );
                        return Flow::Cancel;
                    }
                }
                let uuid_str = format_uuid_dashed(uuid);
                let pname = player.name(&*host).unwrap_or_else(|| "Engineer".into());
                if let Some(db) = shared_world_db() {
                    match db.join_coop_by_code(&code, &uuid_str, &pname) {
                        Ok(isl) => {
                            let mut rt = self.runtime.lock().unwrap();
                            let prev_isl = rt.player_home_island.get(&uuid).cloned();
                            if prev_isl.as_deref() != Some(isl.island_id.as_str()) {
                                let _ = Self::detach_member_from_slots(host, &mut rt, &uuid_str);
                            }
                            rt.player_home_island.insert(uuid, isl.island_id.clone());
                            host.close_menu(uuid);
                            rt.open_modals.remove(&uuid);
                            rt.open_machine_pos.remove(&uuid);
                            rt.extraction_channels.remove(&uuid);
                            let tick_now = rt.tick;
                            if let Some(w) = rt.wilds.as_mut() {
                                w.remove_transit_player(uuid);
                                w.grant_sky_drop_immunity(uuid, tick_now);
                            }
                            let (slot, ready) = match rt.slots.acquire_for_member(
                                &isl.island_id,
                                &uuid_str,
                                Some(uuid),
                            ) {
                                slot_manager::AcquireOutcome::AlreadyLoaded { slot, ready } => {
                                    (slot, ready)
                                }
                                slot_manager::AcquireOutcome::NeedsLoad { slot } => {
                                    self.enqueue_island_load(
                                        host,
                                        &mut rt,
                                        &isl.island_id,
                                        slot,
                                        db,
                                        Some(&isl),
                                    );
                                    (slot, false)
                                }
                                slot_manager::AcquireOutcome::WaitForUnload { slot } => (slot, false),
                            };
                            let spawn = slot.spawn_pos();
                            let target = if ready {
                                spawn
                            } else {
                                [spawn[0], spawn[1] + 2.0, spawn[2]]
                            };
                            let _ = EntityRef::from(player).teleport_to_level(
                                host,
                                DIM_ISLANDS,
                                target,
                                Some([180.0, 10.0]),
                            );
                            let _ = player.set_velocity(host, [0.0, 0.0, 0.0]);
                            apply_dynamic_view_distance(host, &rt, player, DIM_ISLANDS);
                            if let Ok(mut map) = self.online_players.lock() {
                                map.insert(uuid, (pname, isl.island_id.clone()));
                            }
                            self.refresh_online_counters();
                            grant_modded_achievement(host, level, &mut rt, player, "baf2:first_coop");
                            set_toast(&mut rt, uuid, format!("Co-op rejoint : {}", isl.name));
                            push_hud_sync(host, level, &mut rt, player);
                        }
                        Err(e) => {
                            let mut rt = self.runtime.lock().unwrap();
                            let tick = rt.tick;
                            rt.social.record_coop_join_failure(uuid, tick);
                            let _ = player.tell(host, Text::literal(format!("[Co-op] {e}")));
                        }
                    }
                }
                Flow::Cancel
            }
            "coop_kick" => {
                let target_name = match event.command.argument("player") {
                    Some(CommandArgumentValue::String(w)) => w.clone(),
                    _ => String::new(),
                };
                let mut rt = self.runtime.lock().unwrap();
                self.social_kick_coop_member(host, level, &mut rt, player, &target_name);
                Flow::Cancel
            }
            "coop_leave" => {
                let uuid_str = format_uuid_dashed(uuid);
                let pname = player.name(&*host).unwrap_or_else(|| "Engineer".into());
                if let Some(db) = shared_world_db()
                    && let Ok(Some(isl)) = db.find_primary_island_for_player(&uuid_str)
                {
                    match db.leave_coop_island(&isl.island_id, &uuid_str) {
                        Ok(true) => {
                            let fallback_isl = db.ensure_player_island(&uuid_str, &pname).ok().map(|(r, _)| r);
                            let mut rt = self.runtime.lock().unwrap();
                            let old_slot = rt.slots.slot_for_island(&isl.island_id);
                            let _ = Self::detach_member_from_slots(host, &mut rt, &uuid_str);
                            host.close_menu(uuid);
                            rt.open_modals.remove(&uuid);
                            rt.open_machine_pos.remove(&uuid);
                            if let Some(ref fb) = fallback_isl {
                                rt.player_home_island.insert(uuid, fb.island_id.clone());
                                if let Ok(mut map) = self.online_players.lock() {
                                    map.insert(uuid, (pname, fb.island_id.clone()));
                                }
                            } else {
                                rt.player_home_island.remove(&uuid);
                            }
                            let on_old_island = player_dim_id(&*host, player) == DIM_ISLANDS
                                && old_slot.is_some_and(|s| {
                                    EntityRef::from(player).position(&*host).is_some_and(|p| {
                                        s.contains_xz([
                                            p[0].floor() as i32,
                                            p[1].floor() as i32,
                                            p[2].floor() as i32,
                                        ])
                                    })
                                });
                            let _ = player.tell(
                                host,
                                Text::literal(format!("[Co-op] Vous avez quitté {}.", isl.name)),
                            );
                            if on_old_island {
                                self.execute_teleport_home_now(host, level, &mut rt, player);
                            } else {
                                push_hud_sync(host, level, &mut rt, player);
                            }
                        }
                        Ok(false) => {
                            let _ = player.tell(
                                host,
                                Text::literal("[Co-op] Vous êtes propriétaire de votre île"),
                            );
                        }
                        Err(e) => {
                            let _ = player.tell(host, Text::literal(format!("[Co-op] {e}")));
                        }
                    }
                }
                Flow::Cancel
            }
            "visit" => {
                // ADR-0012: `/visit` is STRICTLY request-based — NEVER instant teleport without explicit approval!
                let arg1 = event
                    .command
                    .literals
                    .get(1)
                    .map(|w| w.trim().to_owned())
                    .or_else(|| match event.command.argument("sub").or_else(|| event.command.argument("arg")) {
                        Some(CommandArgumentValue::String(w)) => Some(w.trim().to_owned()),
                        _ => None,
                    })
                    .unwrap_or_default();
                let arg2 = match event.command.argument("target") {
                    Some(CommandArgumentValue::String(w)) => Some(w.trim().to_owned()),
                    _ => None,
                };
                let lower = arg1.to_ascii_lowercase();
                match lower.as_str() {
                    "accept" | "yes" | "oui" => {
                        let mut rt = self.runtime.lock().unwrap();
                        let tick = rt.tick;
                        let Some(req) = rt.social.take_visit_for_host(uuid, arg2.as_deref(), tick) else {
                            let _ = player.tell(host, Text::literal("[Visite] Aucune demande de visite en attente."));
                            return Flow::Cancel;
                        };
                        // P0-25: Re-verify host is STILL an active member and island still allows visitors!
                        let host_uuid_str = format_uuid_dashed(uuid);
                        if let Some(db) = shared_world_db() {
                            let still_member = db
                                .get_member_role(&req.island_id, &host_uuid_str)
                                .ok()
                                .flatten()
                                .is_some();
                            if !still_member {
                                let _ = player.tell(
                                    host,
                                    Text::literal("[Visite] Vous n'êtes plus membre de cette île."),
                                );
                                return Flow::Cancel;
                            }
                            if !db
                                .find_island_by_id(&req.island_id)
                                .ok()
                                .flatten()
                                .is_some_and(|isl| isl.allow_visitors)
                            {
                                let _ = player.tell(
                                    host,
                                    Text::literal("[Visite] Votre île est en mode Privé."),
                                );
                                return Flow::Cancel;
                            }
                        }
                        let Some(visitor) = host.player(req.requester) else {
                            let _ = player.tell(
                                host,
                                Text::literal(format!("[Visite] {} est désormais hors ligne.", req.requester_name)),
                            );
                            return Flow::Cancel;
                        };
                        if check_pvp_combat_locked(host, level, &mut rt, visitor) {
                            let _ = player.tell(
                                host,
                                Text::literal(format!("[Visite] {} est en combat PvP et ne peut pas se téléporter.", req.requester_name)),
                            );
                            return Flow::Cancel;
                        }
                        // P0-25: Require 3s extraction channel when visitor is in PvP Wilds (no instant PvP escape)!
                        let vis_dim = player_dim_id(&*host, visitor);
                        let vis_pos = EntityRef::from(visitor).position(&*host).unwrap_or(HOME_POS);
                        let vis_bpos = [
                            vis_pos[0].floor() as i32,
                            vis_pos[1].floor() as i32,
                            vis_pos[2].floor() as i32,
                        ];
                        if vis_dim == DIM_WILDS_TRANSIT {
                            let _ = player.tell(
                                host,
                                Text::literal("[Visite] Le visiteur est en transit Wilds — réessayez dans 3s."),
                            );
                            return Flow::Cancel;
                        }
                        if multiplayer::is_pvp_allowed_in(&vis_dim, vis_bpos, rt.wilds_seed()) {
                            rt.extraction_channels.insert(
                                visitor.uuid(),
                                ExtractionChannel {
                                    dest: ExtractionDest::VisitIsland {
                                        island_id: req.island_id.clone(),
                                        island_name: req.island_name.clone(),
                                        host_name: req.host_name.clone(),
                                    },
                                    started_tick: tick,
                                    duration_ticks: PVP_EXTRACTION_TICKS,
                                    start_pos: vis_pos,
                                    label: format!("Extraction PvP -> Visite {}", req.island_name),
                                },
                            );
                            set_toast(
                                &mut rt,
                                visitor.uuid(),
                                "Visite acceptée — extraction PvP (3 s), ne bougez pas !",
                            );
                            let _ = player.tell(
                                host,
                                Text::literal(format!(
                                    "[Visite] Demande acceptée — {} extrait de la zone PvP (3s)...",
                                    req.requester_name
                                )),
                            );
                            push_hud_sync(host, level, &mut rt, visitor);
                            return Flow::Cancel;
                        }
                        if self.execute_visit_island_now(
                            host,
                            level,
                            &mut rt,
                            visitor,
                            &req.island_id,
                            &req.island_name,
                            &req.host_name,
                        ) {
                            let _ = player.tell(
                                host,
                                chat_text::visit_active_host_line(&req.requester_name, &req.island_name),
                            );
                        } else {
                            let _ = player.tell(
                                host,
                                Text::literal("[Visite] Votre île n'est pas prête ou n'est plus chargée."),
                            );
                        }
                    }
                    "deny" | "no" | "non" => {
                        let mut rt = self.runtime.lock().unwrap();
                        let tick = rt.tick;
                        if let Some(req) = rt.social.take_visit_for_host(uuid, arg2.as_deref(), tick) {
                            let _ = player.tell(
                                host,
                                Text::literal(format!("[Visite] Demande de {} refusée.", req.requester_name)),
                            );
                            if let Some(vp) = host.player(req.requester) {
                                let _ = vp.tell(
                                    host,
                                    Text::literal(format!("[Visite] {} a refusé votre demande de visite.", req.host_name)),
                                );
                            }
                        } else {
                            let _ = player.tell(host, Text::literal("[Visite] Aucune demande de visite en attente."));
                        }
                    }
                    "cancel" => {
                        let cancelled = self.runtime.lock().unwrap().social.cancel_visit_from(uuid);
                        if cancelled.is_empty() {
                            let _ = player.tell(host, Text::literal("[Visite] Aucune demande sortante active."));
                        } else {
                            for req in &cancelled {
                                if let Some(hp) = host.player(req.host_player) {
                                    let _ = hp.tell(
                                        host,
                                        Text::literal(format!("[Visite] {} a annulé sa demande de visite.", req.requester_name)),
                                    );
                                }
                            }
                            let _ = player.tell(host, Text::literal("[Visite] Demande de visite annulée."));
                        }
                    }
                    "kick" => {
                        self.kick_visitor_from_island(host, level, player, arg2.as_deref().unwrap_or(""));
                    }
                    _ => {
                        let target_name = arg1;
                        if target_name.is_empty() {
                            let _ = player.tell(
                                host,
                                Text::literal("[Visite] Usage : /visit <joueur> | accept | deny | cancel | kick <joueur>"),
                            );
                            return Flow::Cancel;
                        }
                        let mut rt = self.runtime.lock().unwrap();
                        self.social_request_visit(host, level, &mut rt, player, &target_name);
                    }
                }
                Flow::Cancel
            }
            "privacy" => {
                let mode = event
                    .command
                    .literals
                    .get(1)
                    .map(|w| w.to_ascii_lowercase())
                    .or_else(|| match event.command.argument("mode") {
                        Some(CommandArgumentValue::String(w)) => Some(w.to_ascii_lowercase()),
                        _ => None,
                    })
                    .unwrap_or_default();
                let allow = matches!(mode.as_str(), "public" | "open" | "on");
                let mut rt = self.runtime.lock().unwrap();
                self.social_set_island_privacy(host, level, &mut rt, player, allow);
                Flow::Cancel
            }
            "leaderboard" => {
                if let Some(db) = shared_world_db()
                    && let Ok(rows) = db.leaderboard(10)
                {
                    let _ = player.tell(host, Text::literal("=== Classement Îles (play.minefactory.fr) ==="));
                    for (idx, row) in rows.iter().enumerate() {
                        let _ = player.tell(
                            host,
                            Text::literal(format!(
                                "#{} {} ({}) — Tier {} · Forge {} · {:.0} E · {} membre(s)",
                                idx + 1,
                                row.name,
                                row.owner_name,
                                tier_short_code(row.core_tier),
                                row.star_forge_deliveries,
                                row.power,
                                row.member_count
                            )),
                        );
                    }
                }
                Flow::Cancel
            }
            "claim_recovery" => {
                if self.staff.is_quarantined_staff(uuid) {
                    let _ = player.tell(host, Text::literal("[Recovery] Désactivé en mode /staff ou Admin Lab."));
                    return Flow::Cancel;
                }
                if self.staff.is_eco_frozen(uuid) {
                    let _ = player.tell(host, Text::literal("[Recovery] Vos opérations économiques sont suspendues."));
                    return Flow::Cancel;
                }
                if !self.staff.inner.lock().unwrap().runtime_config.eco_recovery_claim_enabled {
                    let _ = player.tell(host, Text::literal("[Recovery] Temporairement suspendu par l'administration."));
                    return Flow::Cancel;
                }
                let uuid_str = format_uuid_dashed(uuid);
                // P0-23: Two-phase delivery — deliver items BEFORE marking each batch claimed!
                if let Some(db) = shared_world_db()
                    && let Ok(batches) = db.list_unclaimed_recovery_chests(&uuid_str)
                {
                    if batches.is_empty() {
                        let _ = player.tell(
                            host,
                            Text::literal("[Recovery] Aucun coffre de récupération en attente."),
                        );
                    } else {
                        let mut total_items = 0u32;
                        let mut claimed_batches = 0u32;
                        for b in batches {
                            let mut batch_ok = true;
                            let mut batch_items = 0u32;
                            for it in &b.items {
                                if self.staff.is_item_eco_blocked(&it.item_id) {
                                    let _ = player.tell(
                                        host,
                                        Text::literal(format!(
                                            "[Recovery] L'item {} est temporairement bloqué par l'administration.",
                                            it.item_id
                                        )),
                                    );
                                    batch_ok = false;
                                    break;
                                }
                                if give_item(host, player, &it.item_id, it.count) {
                                    batch_items = batch_items.saturating_add(it.count);
                                } else {
                                    batch_ok = false;
                                    break;
                                }
                            }
                            if batch_ok {
                                if db.mark_recovery_chest_claimed(b.id, &uuid_str).unwrap_or(false) {
                                    claimed_batches += 1;
                                    total_items = total_items.saturating_add(batch_items);
                                }
                            } else {
                                let _ = player.tell(
                                    host,
                                    Text::literal("[Recovery] Livraison interrompue (réessayez en vie / sur votre île)."),
                                );
                                break;
                            }
                        }
                        if claimed_batches > 0 {
                            let mut rt = self.runtime.lock().unwrap();
                            set_toast(
                                &mut rt,
                                uuid,
                                format!("Coffre de récupération réclamé (+{total_items} items)!"),
                            );
                            push_hud_sync(host, level, &mut rt, player);
                        }
                    }
                }
                Flow::Cancel
            }
            "trade" => {
                let target_name = match event.command.argument("player") {
                    Some(CommandArgumentValue::String(w)) => w.clone(),
                    _ => String::new(),
                };
                let mut rt = self.runtime.lock().unwrap();
                self.social_request_trade(host, level, &mut rt, player, &target_name);
                Flow::Cancel
            }
            "trade_accept" => {
                {
                    let mut rt = self.runtime.lock().unwrap();
                    if check_pvp_combat_locked(host, level, &mut rt, player) {
                        return Flow::Cancel;
                    }
                    let dim = player_dim_id(&*host, player);
                    let pos = EntityRef::from(player).position(&*host).unwrap_or([0.0; 3]);
                    let bp = [pos[0].floor() as i32, pos[1].floor() as i32, pos[2].floor() as i32];
                    if multiplayer::is_pvp_allowed_in(&dim, bp, rt.wilds_seed()) || dim == DIM_WILDS_TRANSIT {
                        let _ = player.tell(
                            host,
                            Text::literal("[Trade] Impossible d'accepter un échange en zone PvP Wilds ou Transit."),
                        );
                        return Flow::Cancel;
                    }
                }
                let res = self.trades.lock().unwrap().accept_trade(uuid).cloned();
                match res {
                    Ok(sess) => {
                        let msg = chat_text::trade_active_line(&sess.player_a_name, &sess.player_b_name);
                        if let Some(pa) = host.player(sess.player_a) {
                            let _ = pa.tell(host, msg.clone());
                        }
                        if let Some(pb) = host.player(sess.player_b) {
                            let _ = pb.tell(host, msg);
                        }
                    }
                    Err(e) => {
                        let _ = player.tell(host, Text::literal(format!("[Trade] {e}")));
                    }
                }
                Flow::Cancel
            }
            "trade_add" => {
                {
                    let mut rt = self.runtime.lock().unwrap();
                    if check_pvp_combat_locked(host, level, &mut rt, player) {
                        return Flow::Cancel;
                    }
                }
                let count = match event.command.argument("count") {
                    Some(CommandArgumentValue::Integer(n)) => (*n).clamp(1, 512) as u32,
                    _ => 1,
                };
                let Some((held_id, _)) = held_main_hand(&*host, player) else {
                    let _ = player.tell(
                        host,
                        Text::literal("[Trade] Tenez l'item à proposer en main principale"),
                    );
                    return Flow::Cancel;
                };
                if self.staff.is_item_eco_blocked(&held_id) {
                    let _ = player.tell(
                        host,
                        Text::literal(format!(
                            "[Trade] L'item {held_id} est temporairement suspendu des échanges par l'administration."
                        )),
                    );
                    return Flow::Cancel;
                }
                let owned = count_unworn_in_inventory(&*host, player, &held_id);
                if owned == 0 {
                    let _ = player.tell(host, Text::literal("[Trade] Un objet usé ne s'échange pas."));
                    return Flow::Cancel;
                }
                let already_offered = self.trades.lock().unwrap().offered_count(uuid, &held_id);
                let needed_total = already_offered.saturating_add(count);
                if owned < needed_total {
                    let _ = player.tell(
                        host,
                        Text::literal(format!(
                            "[Trade] Stock insuffisant ({owned} disponibles < {needed_total} au total)"
                        )),
                    );
                    return Flow::Cancel;
                }
                let res = self
                    .trades
                    .lock()
                    .unwrap()
                    .add_offer(uuid, held_id.clone(), count)
                    .cloned();
                match res {
                    Ok(sess) => {
                        let summary = chat_text::trade_offer_updated_line(count, &short_name(&held_id));
                        if let Some(pa) = host.player(sess.player_a) {
                            let _ = pa.tell(host, summary.clone());
                        }
                        if let Some(pb) = host.player(sess.player_b) {
                            let _ = pb.tell(host, summary);
                        }
                    }
                    Err(e) => {
                        let _ = player.tell(host, Text::literal(format!("[Trade] {e}")));
                    }
                }
                Flow::Cancel
            }
            "trade_confirm" => {
                {
                    let mut rt = self.runtime.lock().unwrap();
                    if check_pvp_combat_locked(host, level, &mut rt, player) {
                        return Flow::Cancel;
                    }
                }
                let finalized = {
                    let mut mgr = self.trades.lock().unwrap();
                    mgr.confirm(uuid)
                };
                match finalized {
                    Ok(None) => {
                        let _ = player.tell(
                            host,
                            Text::literal("[Trade] Confirmation enregistrée. En attente de l'autre joueur..."),
                        );
                    }
                    Ok(Some(sess)) => {
                        let (Some(pa), Some(pb), Some(db)) = (
                            host.player(sess.player_a),
                            host.player(sess.player_b),
                            shared_world_db(),
                        ) else {
                            let _ = player.tell(
                                host,
                                Text::literal("[Trade] Échange annulé : joueur déconnecté"),
                            );
                            return Flow::Cancel;
                        };
                        {
                            let rt = self.runtime.lock().unwrap();
                            let a_dim = player_dim_id(&*host, pa);
                            let a_pos = EntityRef::from(pa).position(&*host).unwrap_or([0.0; 3]);
                            let a_bp = [a_pos[0].floor() as i32, a_pos[1].floor() as i32, a_pos[2].floor() as i32];
                            let b_dim = player_dim_id(&*host, pb);
                            let b_pos = EntityRef::from(pb).position(&*host).unwrap_or([0.0; 3]);
                            let b_bp = [b_pos[0].floor() as i32, b_pos[1].floor() as i32, b_pos[2].floor() as i32];
                            if rt.pvp_combat_remaining_secs(sess.player_a) > 0
                                || rt.pvp_combat_remaining_secs(sess.player_b) > 0
                                || multiplayer::is_pvp_allowed_in(&a_dim, a_bp, rt.wilds_seed())
                                || multiplayer::is_pvp_allowed_in(&b_dim, b_bp, rt.wilds_seed())
                            {
                                let msg = "[Trade] Annulé : un joueur est en combat ou en zone PvP Wilds.";
                                let _ = pa.tell(host, Text::literal(msg));
                                let _ = pb.tell(host, Text::literal(msg));
                                return Flow::Cancel;
                            }
                        }
                        let a_uuid = format_uuid_dashed(sess.player_a);
                        let b_uuid = format_uuid_dashed(sess.player_b);
                        let mut overflow_a = 0u32;
                        let mut overflow_b = 0u32;
                        let swap_res = trade::execute_atomic_trade(
                            db,
                            &sess,
                            &a_uuid,
                            &b_uuid,
                            |oa, ob| {
                                for it in oa {
                                    if count_unworn_in_inventory(&*host, pa, &it.item_id) < it.count {
                                        return Err(format!(
                                            "{} ne possède plus {}x {}",
                                            sess.player_a_name, it.count, it.item_id
                                        ));
                                    }
                                }
                                for it in ob {
                                    if count_unworn_in_inventory(&*host, pb, &it.item_id) < it.count {
                                        return Err(format!(
                                            "{} ne possède plus {}x {}",
                                            sess.player_b_name, it.count, it.item_id
                                        ));
                                    }
                                }
                                for it in oa {
                                    consume_unworn_from_inventory(host, pa, &it.item_id, it.count);
                                }
                                for it in ob {
                                    consume_unworn_from_inventory(host, pb, &it.item_id, it.count);
                                }
                                // Route trade overflow straight to `recovery_chests` (NEVER drop on floor
                                // in Hub or on visited islands where others could steal or lose items!).
                                let deliver_trade_safe = |host: &mut dyn ServerHost,
                                                          recipient: PlayerRef,
                                                          recipient_uuid: &str,
                                                          item_id: &str,
                                                          mut count: u32|
                                 -> u32 {
                                    let max_stack = native_slots::item_max_stack_size(&*host, item_id);
                                    let mut recovered = 0u32;
                                    while count > 0 {
                                        let chunk = count.min(max_stack);
                                        if let Some(stack) = make_stack(&*host, item_id, chunk) {
                                            if recipient.give_stack(host, stack).is_err() {
                                                let _ = db.insert_recovery_item(
                                                    recipient_uuid,
                                                    "trade_overflow",
                                                    item_id,
                                                    chunk,
                                                    None,
                                                );
                                                recovered = recovered.saturating_add(chunk);
                                            }
                                        } else {
                                            break;
                                        }
                                        count -= chunk;
                                    }
                                    recovered
                                };
                                for it in oa {
                                    overflow_b = overflow_b.saturating_add(deliver_trade_safe(
                                        host,
                                        pb,
                                        &b_uuid,
                                        &it.item_id,
                                        it.count,
                                    ));
                                }
                                for it in ob {
                                    overflow_a = overflow_a.saturating_add(deliver_trade_safe(
                                        host,
                                        pa,
                                        &a_uuid,
                                        &it.item_id,
                                        it.count,
                                    ));
                                }
                                Ok(())
                            },
                        );
                        match swap_res {
                            Ok(()) | Err(trade::TradeExecError::SwapDoneLedgerError(_)) => {
                                if let Err(trade::TradeExecError::SwapDoneLedgerError(err)) = swap_res {
                                    log::warn!(
                                        "baf2_engine: trade {} swapped cleanly but ledger write failed: {err}",
                                        sess.trade_id
                                    );
                                }
                                {
                                    let mut rt = self.runtime.lock().unwrap();
                                    grant_modded_achievement(host, level, &mut rt, pa, "baf2:first_trade");
                                    grant_modded_achievement(host, level, &mut rt, pb, "baf2:first_trade");
                                }
                                let ok_msg = format!(
                                    "[Trade] Échange atomique validé ({}) !",
                                    sess.trade_id
                                );
                                let _ = pa.tell(host, Text::literal(ok_msg.clone()));
                                let _ = pb.tell(host, Text::literal(ok_msg));
                                if overflow_a > 0 {
                                    let _ = pa.tell(
                                        host,
                                        Text::literal(format!(
                                            "[Trade] Inventaire plein : {overflow_a} item(s) sécurisé(s) dans votre coffre de récupération (/claim_recovery)."
                                        )),
                                    );
                                }
                                if overflow_b > 0 {
                                    let _ = pb.tell(
                                        host,
                                        Text::literal(format!(
                                            "[Trade] Inventaire plein : {overflow_b} item(s) sécurisé(s) dans votre coffre de récupération (/claim_recovery)."
                                        )),
                                    );
                                }
                            }
                            Err(trade::TradeExecError::Aborted(e)) => {
                                let err_msg = format!("[Trade] Annulé (anti-dupe) : {e}");
                                let _ = pa.tell(host, Text::literal(err_msg.clone()));
                                let _ = pb.tell(host, Text::literal(err_msg));
                            }
                        }
                    }
                    Err(e) => {
                        let _ = player.tell(host, Text::literal(format!("[Trade] {e}")));
                    }
                }
                Flow::Cancel
            }
            "trade_cancel" => {
                if let Some(sess) = self.trades.lock().unwrap().cancel_for_player(uuid) {
                    if let Some(pa) = host.player(sess.player_a) {
                        let _ = pa.tell(host, Text::literal("[Trade] Échange annulé."));
                    }
                    if let Some(pb) = host.player(sess.player_b) {
                        let _ = pb.tell(host, Text::literal("[Trade] Échange annulé."));
                    }
                } else {
                    let _ = player.tell(host, Text::literal("[Trade] Aucun échange actif."));
                }
                Flow::Cancel
            }
            "wilds" => {
                let mut rt = self.runtime.lock().unwrap();
                self.handle_ui_action(
                    host,
                    level,
                    &mut rt,
                    uuid,
                    UiAction::TeleportWilds { biome: 0 },
                );
                Flow::Cancel
            }
            "back" => {
                let mut rt = self.runtime.lock().unwrap();
                let is_admin = perm >= community::ROLE_ADMIN;
                self.request_back_teleport(host, level, &mut rt, player, is_admin);
                Flow::Cancel
            }
            "wp" | "waypoint" => {
                let sub = event
                    .command
                    .literals
                    .get(1)
                    .map(|s| s.to_ascii_lowercase())
                    .unwrap_or_default();
                let mut rt = self.runtime.lock().unwrap();
                let seed = rt.wilds_seed();
                let in_wilds = is_wilds_dimension(&player_dim_id(&*host, player));
                match sub.as_str() {
                    "clear" => {
                        if rt.player_wilds_waypoint.remove(&uuid).is_some() {
                            let _ = player.tell(host, Text::literal("📍 Repère Wilds retiré."));
                            set_toast(&mut rt, uuid, "📍 Repère Wilds retiré.");
                        } else {
                            let _ = player.tell(host, Text::literal("📍 Aucun repère Wilds actif."));
                        }
                        push_hud_sync(host, level, &mut rt, player);
                    }
                    "death" => {
                        if let Some(&(dseed, dpos)) = rt.player_wilds_death_pos.get(&uuid)
                            && dseed == seed
                        {
                            rt.player_wilds_waypoint.insert(
                                uuid,
                                (
                                    seed,
                                    WildsWaypointSync {
                                        kind: WildsWaypointKind::Death,
                                        target: [
                                            f64::from(dpos[0]) + 0.5,
                                            f64::from(dpos[1]) + 0.5,
                                            f64::from(dpos[2]) + 0.5,
                                        ],
                                        label: "Dernière mort".to_owned(),
                                        accent_argb: 0xFFEF4444,
                                    },
                                ),
                            );
                            let note = if in_wilds {
                                format!("📍 Repère activé : Dernière mort (x {}, z {}).", dpos[0], dpos[2])
                            } else {
                                format!(
                                    "📍 Repère enregistré pour The Wilds : Dernière mort (x {}, z {}).",
                                    dpos[0], dpos[2]
                                )
                            };
                            let _ = player.tell(host, Text::literal(note.clone()));
                            set_toast(&mut rt, uuid, note);
                            push_hud_sync(host, level, &mut rt, player);
                        } else {
                            let _ = player.tell(
                                host,
                                Text::literal("📍 Aucune mort récente dans ce cycle de The Wilds."),
                            );
                        }
                    }
                    "drop" => {
                        if let Some(pos) = rt.wilds_events.latest_drop() {
                            rt.player_wilds_waypoint.insert(
                                uuid,
                                (
                                    seed,
                                    WildsWaypointSync {
                                        kind: WildsWaypointKind::SupplyDrop,
                                        target: [
                                            f64::from(pos[0]) + 0.5,
                                            f64::from(pos[1]) + 0.5,
                                            f64::from(pos[2]) + 0.5,
                                        ],
                                        label: "Largage".to_owned(),
                                        accent_argb: 0xFF38BDF8,
                                    },
                                ),
                            );
                            let note = if in_wilds {
                                format!("📍 Repère activé : Largage (x {}, z {}).", pos[0], pos[2])
                            } else {
                                format!("📍 Repère enregistré pour The Wilds : Largage (x {}, z {}).", pos[0], pos[2])
                            };
                            let _ = player.tell(host, Text::literal(note.clone()));
                            set_toast(&mut rt, uuid, note);
                            push_hud_sync(host, level, &mut rt, player);
                        } else {
                            let _ = player.tell(
                                host,
                                Text::literal("📍 Aucun largage de ravitaillement actif en ce moment."),
                            );
                        }
                    }
                    "star" => {
                        if let Some(pos) = rt.wilds_events.latest_star() {
                            rt.player_wilds_waypoint.insert(
                                uuid,
                                (
                                    seed,
                                    WildsWaypointSync {
                                        kind: WildsWaypointKind::ShootingStar,
                                        target: [
                                            f64::from(pos[0]) + 0.5,
                                            f64::from(pos[1]) + 0.5,
                                            f64::from(pos[2]) + 0.5,
                                        ],
                                        label: "Étoile filante".to_owned(),
                                        accent_argb: 0xFFFACC15,
                                    },
                                ),
                            );
                            let note = if in_wilds {
                                format!("📍 Repère activé : Étoile filante (x {}, z {}).", pos[0], pos[2])
                            } else {
                                format!(
                                    "📍 Repère enregistré pour The Wilds : Étoile filante (x {}, z {}).",
                                    pos[0], pos[2]
                                )
                            };
                            let _ = player.tell(host, Text::literal(note.clone()));
                            set_toast(&mut rt, uuid, note);
                            push_hud_sync(host, level, &mut rt, player);
                        } else {
                            let _ = player.tell(
                                host,
                                Text::literal("📍 Aucune étoile filante récente dans The Wilds."),
                            );
                        }
                    }
                    "pin" => {
                        let kind_str = match event.command.argument("kind") {
                            Some(CommandArgumentValue::String(s)) => s.to_ascii_lowercase(),
                            _ => "site".to_owned(),
                        };
                        let (Some(CommandArgumentValue::Integer(x)), Some(CommandArgumentValue::Integer(y)), Some(CommandArgumentValue::Integer(z))) = (
                            event.command.argument("x"),
                            event.command.argument("y"),
                            event.command.argument("z"),
                        ) else {
                            let _ = player.tell(host, Text::literal("📍 Usage : /wp pin <drop|star|wonder|death|site> <x> <y> <z> [nom]"));
                            return Flow::Cancel;
                        };
                        let half = horizon_baf2_proto::WILDS_HALF_SIZE;
                        if x.abs() > half || z.abs() > half {
                            let _ = player.tell(host, Text::literal("📍 Coordonnées hors des limites de The Wilds (±768)."));
                            return Flow::Cancel;
                        }
                        let (kind, default_label, accent_argb) = match kind_str.as_str() {
                            "drop" => (WildsWaypointKind::SupplyDrop, "Largage", 0xFF38BDF8),
                            "star" => (WildsWaypointKind::ShootingStar, "Étoile filante", 0xFFFACC15),
                            "wonder" => (WildsWaypointKind::Wonder, "Merveille", 0xFFC084FC),
                            "death" => (WildsWaypointKind::Death, "Dernière mort", 0xFFEF4444),
                            _ => (WildsWaypointKind::Site, "Repère", 0xFF34D399),
                        };
                        let label = match event.command.argument("label") {
                            Some(CommandArgumentValue::String(s)) if !s.trim().is_empty() => {
                                s.trim().chars().take(28).collect()
                            }
                            _ => default_label.to_owned(),
                        };
                        let pos = [*x, (*y).clamp(1, 250), *z];
                        rt.player_wilds_waypoint.insert(
                            uuid,
                            (
                                seed,
                                WildsWaypointSync {
                                    kind,
                                    target: [
                                        f64::from(pos[0]) + 0.5,
                                        f64::from(pos[1]) + 0.5,
                                        f64::from(pos[2]) + 0.5,
                                    ],
                                    label: label.clone(),
                                    accent_argb,
                                },
                            ),
                        );
                        let _ = player.play_sound(
                            host,
                            "minecraft:ui.button.click",
                            SoundSource::Players,
                            0.5,
                            1.25,
                        );
                        let note = if in_wilds {
                            format!("📍 Repère activé : {label} (x {}, z {}).", pos[0], pos[2])
                        } else {
                            format!(
                                "📍 Repère enregistré pour The Wilds : {label} (x {}, z {}).",
                                pos[0], pos[2]
                            )
                        };
                        let _ = player.tell(host, Text::literal(note.clone()));
                        set_toast(&mut rt, uuid, note);
                        push_hud_sync(host, level, &mut rt, player);
                    }
                    _ => {
                        if let Some((wseed, wp)) = rt.player_wilds_waypoint.get(&uuid)
                            && *wseed == seed
                        {
                            let _ = player.tell(
                                host,
                                Text::literal(format!(
                                    "📍 Repère Wilds actif : {} (x {}, z {}) — /wp clear pour retirer.",
                                    wp.label,
                                    wp.target[0].floor() as i32,
                                    wp.target[2].floor() as i32
                                )),
                            );
                        } else {
                            let _ = player.tell(
                                host,
                                Text::literal(
                                    "📍 Repères Wilds : /wp death · /wp drop · /wp star · /wp clear (ou cliquez [📍 Suivre] dans le chat).",
                                ),
                            );
                        }
                    }
                }
                Flow::Cancel
            }
            "kit" => {
                grant_starter_kit(host, player);
                let mut rt = self.runtime.lock().unwrap();
                set_toast(&mut rt, uuid, "Kit de démarrage Minefactory reçu !");
                push_hud_sync(host, level, &mut rt, player);
                Flow::Cancel
            }
            "factory" => {
                let rt = self.runtime.lock().unwrap();
                let slot = rt.slot_for_player(uuid);
                let (m, b) = count_machines_and_belts_for_slot(&rt, slot);
                let isl_power = slot_power_get(&rt, slot);
                let isl_cap = power_capacity_for_slot(&rt, slot);
                let isl_net = slot_power_net(&rt, slot);
                let isl_tier = rt.player_progress(uuid).core_tier.max(1);
                let _ = player.tell(
                    host,
                    Text::literal(format!(
                        "[Minefactory] Île ({},{}) · Core T{} | Energie {:.0}/{:.0} E ({:+.0}/s) | Machines {m} · Convoyeurs {b}",
                        slot.x,
                        slot.z,
                        isl_tier,
                        isl_power,
                        isl_cap,
                        isl_net
                    )),
                );
                Flow::Cancel
            }
            "islands" => {
                let rt = self.runtime.lock().unwrap();
                let _ = player.tell(
                    host,
                    Text::literal(format!(
                        "[Minefactory] {} île(s) chargée(s) en cluster dense sur la Map Îles (/home · /hub · /wilds · /visit <joueur>).",
                        rt.slots.active_count()
                    )),
                );
                Flow::Cancel
            }
            "report" | "staff" | "fly" | "god" | "vanish" | "speed" | "sc" | "invsee"
            | "unstuck" | "freeze" | "unfreeze" | "summon" | "admin" => {
                self.handle_staff_command(host, level, player, perm, first, event)
            }
            "give_mf" | "give_baf2" => {
                if !self.can_use_sandbox_dev_cmd(&*host, player, perm) {
                    let mut rt = self.runtime.lock().unwrap();
                    set_toast(&mut rt, uuid, "/give_mf désactivé en survie production (Admin Lab uniquement)");
                    push_hud_sync(host, level, &mut rt, player);
                    return Flow::Cancel;
                }
                let item = match event.command.argument("item") {
                    Some(CommandArgumentValue::String(w)) => w.as_str(),
                    _ => "conveyor_belt",
                };
                let count = match event.command.argument("count") {
                    Some(CommandArgumentValue::Integer(n)) => (*n).clamp(1, 64) as u32,
                    _ => 1,
                };
                let full_id = if item.contains(':') {
                    item.to_owned()
                } else {
                    let baf2_try = format!("baf2:{item}");
                    if make_stack(&*host, &baf2_try, 1).is_some() {
                        baf2_try
                    } else {
                        format!("minecraft:{item}")
                    }
                };
                let mut rt = self.runtime.lock().unwrap();
                if give_item(host, player, &full_id, count) {
                    set_toast(&mut rt, uuid, format!("+{count}x {}", short_name(&full_id)));
                } else {
                    set_toast(&mut rt, uuid, format!("Item inconnu: {item}"));
                }
                push_hud_sync(host, level, &mut rt, player);
                Flow::Cancel
            }
            "set_tier" => {
                if !self.can_use_sandbox_dev_cmd(&*host, player, perm) {
                    let mut rt = self.runtime.lock().unwrap();
                    set_toast(&mut rt, uuid, "/set_tier désactivé en survie production (Admin Lab uniquement)");
                    push_hud_sync(host, level, &mut rt, player);
                    return Flow::Cancel;
                }
                let target_t = match event.command.argument("tier") {
                    Some(CommandArgumentValue::Integer(n)) => (*n).clamp(1, MAX_CORE_TIER as i32) as u32,
                    _ => 1,
                };
                let mut rt = self.runtime.lock().unwrap();
                let slot = rt.slot_for_player(uuid);
                let Some((isl_id, prev_t, cur_exp)) = ({
                    if let Some((id, prog)) = rt.player_progress_mut(uuid) {
                        let prev = prog.core_tier.clamp(1, MAX_CORE_TIER);
                        let exp = prog.expanded_tier.max(1);
                        prog.core_tier = target_t;
                        prog.expanded_tier = target_t;
                        Some((id, prev, exp))
                    } else {
                        None
                    }
                }) else {
                    return Flow::Cancel;
                };
                rt.dirty = true;
                let from_r = island_radius_for_tier(cur_exp);
                let to_r = island_radius_for_tier(target_t);
                world_gen::evolve_homestead_core_at(host, level, slot.anchor(), target_t);
                if to_r > from_r {
                    rt.expansion_jobs.push(world_gen::create_expansion_job(
                        isl_id, slot, from_r, to_r, cur_exp, target_t,
                    ));
                }
                let diam = island_diameter_for_tier(target_t);
                set_toast(
                    &mut rt,
                    uuid,
                    format!(
                        "Core T{} -> T{} ({}) · Island {diam}x{diam}!",
                        tier_short_code(prev_t),
                        tier_short_code(target_t),
                        horizon_baf2_proto::tier_display_name(target_t)
                    ),
                );
                push_hud_sync(host, level, &mut rt, player);
                Flow::Cancel
            }
            "couleur" | "color" => {
                let value = match event.command.argument("couleur") {
                    Some(CommandArgumentValue::String(s)) => s.as_str(),
                    _ => "",
                };
                run_color_command(host, player, &event.command.literals, value);
                Flow::Cancel
            }
            "step" => {
                let mut rt = self.runtime.lock().unwrap();
                let cur = rt.is_auto_step_enabled(uuid);
                let mode_str = event
                    .command
                    .literals
                    .get(1)
                    .cloned()
                    .or_else(|| match event.command.argument("mode") {
                        Some(CommandArgumentValue::String(w)) => Some(w.clone()),
                        _ => None,
                    });
                let next = match mode_str {
                    Some(w) => {
                        let m = w.trim().to_ascii_lowercase();
                        if matches!(m.as_str(), "on" | "1" | "true" | "auto" | "oui") {
                            true
                        } else if matches!(m.as_str(), "off" | "0" | "false" | "vanilla" | "non") {
                            false
                        } else {
                            !cur
                        }
                    }
                    _ => !cur,
                };
                self.handle_ui_action(host, level, &mut rt, uuid, UiAction::SetAutoStep { enabled: next });
                let _ = player.tell(
                    host,
                    Text::literal(if next {
                        "[Minefactory] Montée auto 1 bloc activée (step_height=1.0625)."
                    } else {
                        "[Minefactory] Montée auto 1 bloc désactivée (Vanilla · step_height=0.6)."
                    }),
                );
                Flow::Cancel
            }
            "rd" => {
                let mut rt = self.runtime.lock().unwrap();
                let cur = rt.is_dynamic_view_enabled(uuid);
                let mode_str = event
                    .command
                    .literals
                    .get(1)
                    .cloned()
                    .or_else(|| match event.command.argument("mode") {
                        Some(CommandArgumentValue::String(w)) => Some(w.clone()),
                        _ => None,
                    });
                let next = match mode_str {
                    Some(w) => {
                        let m = w.trim().to_ascii_lowercase();
                        if matches!(m.as_str(), "on" | "1" | "true" | "auto" | "oui") {
                            true
                        } else if matches!(m.as_str(), "off" | "0" | "false" | "manual" | "non") {
                            false
                        } else {
                            !cur
                        }
                    }
                    _ => !cur,
                };
                self.handle_ui_action(
                    host,
                    level,
                    &mut rt,
                    uuid,
                    UiAction::SetDynamicRenderDistance { enabled: next },
                );
                let _ = player.tell(
                    host,
                    Text::literal(if next {
                        "[Minefactory] Render Distance Dynamique activée (Hub 6 · Îles 8 · Wilds 12)."
                    } else {
                        "[Minefactory] Render Distance Dynamique désactivée (mode manuel jusqu'à 12 chunks)."
                    }),
                );
                Flow::Cancel
            }
            _ => Flow::Continue,
        }
    }

    /// Opens the 100% native Horizon `ModalKind::PlayerProfile` modal for `target_name`.
    pub(crate) fn open_player_profile_modal(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        rt: &mut FactoryRuntime,
        player: PlayerRef,
        target_name: &str,
    ) {
        let trimmed = target_name.trim();
        let resolved = if trimmed.is_empty() {
            player.name(&*host).unwrap_or_else(|| "Engineer".into())
        } else {
            trimmed.to_owned()
        };
        let pos = EntityRef::from(player)
            .position(&*host)
            .map(|p| [p[0].floor() as i32, p[1].floor() as i32, p[2].floor() as i32])
            .unwrap_or([0, 64, 0]);
        open_modal_for_player(
            host,
            level,
            rt,
            player,
            ModalKind::PlayerProfile,
            pos,
            "",
            &resolved,
            false,
        );
    }

    pub(crate) fn social_send_tpa(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        rt: &mut FactoryRuntime,
        player: PlayerRef,
        target_name: &str,
        here: bool,
    ) {
        let uuid = player.uuid();
        if check_pvp_combat_locked(host, level, rt, player) {
            return;
        }
        let s_dim = player_dim_id(&*host, player);
        let s_pos = EntityRef::from(player).position(&*host).unwrap_or([0.0; 3]);
        let s_bpos = [s_pos[0].floor() as i32, s_pos[1].floor() as i32, s_pos[2].floor() as i32];
        if multiplayer::is_pvp_allowed_in(&s_dim, s_bpos, rt.wilds_seed())
            || s_dim == DIM_WILDS_TRANSIT
        {
            let _ = player.tell(
                host,
                Text::literal("[TPA] Téléportation entre joueurs bloquée en zone PvP Wilds ou Transit."),
            );
            set_toast(rt, uuid, "TPA bloqué en zone PvP Wilds.");
            return;
        }
        let viewer_is_staff = self
            .staff
            .effective_role(uuid, player.permission_level(&*host).unwrap_or(0))
            .is_staff();
        let target_opt = host.players().server_players().into_iter().find(|&p| {
            (!self.staff.is_vanished(p.uuid()) || viewer_is_staff)
                && p.name(&*host)
                    .is_some_and(|n| n.eq_ignore_ascii_case(target_name.trim()))
        });
        let Some(target_p) = target_opt else {
            let _ = player.tell(
                host,
                Text::literal(format!("[TPA] Joueur '{target_name}' hors ligne.")),
            );
            set_toast(rt, uuid, format!("{target_name} est hors ligne."));
            return;
        };
        let t_dim = player_dim_id(&*host, target_p);
        let t_pos = EntityRef::from(target_p).position(&*host).unwrap_or([0.0; 3]);
        let t_bpos = [t_pos[0].floor() as i32, t_pos[1].floor() as i32, t_pos[2].floor() as i32];
        if multiplayer::is_pvp_allowed_in(&t_dim, t_bpos, rt.wilds_seed())
            || t_dim == DIM_WILDS_TRANSIT
        {
            let _ = player.tell(
                host,
                Text::literal("[TPA] Impossible : ce joueur se trouve dans une zone PvP Wilds (anti-embuscade)."),
            );
            set_toast(rt, uuid, "Impossible : joueur en zone PvP Wilds.");
            return;
        }
        let fname = player.name(&*host).unwrap_or_else(|| "Engineer".into());
        let tname = target_p.name(&*host).unwrap_or_else(|| target_name.to_owned());
        let tick = rt.tick;
        match rt
            .social
            .create_tpa_request(uuid, fname.clone(), target_p.uuid(), tname.clone(), here, tick)
        {
            Ok(_) => {
                let _ = player.tell(host, chat_text::tpa_sent_line(&tname, here));
                let _ = target_p.tell(host, chat_text::tpa_received_line(&fname, here));
                let _ = target_p.play_sound(
                    host,
                    "minecraft:block.note_block.pling",
                    SoundSource::Players,
                    0.65,
                    1.25,
                );
                set_toast(rt, uuid, format!("Demande TPA envoyée à {tname}."));
            }
            Err(e) => {
                let _ = player.tell(host, Text::literal(format!("[TPA] {e}")));
                set_toast(rt, uuid, e);
            }
        }
    }

    pub(crate) fn social_request_visit(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        rt: &mut FactoryRuntime,
        player: PlayerRef,
        target_name: &str,
    ) {
        let uuid = player.uuid();
        if check_pvp_combat_locked(host, level, rt, player) {
            return;
        }
        let Some(db) = shared_world_db() else {
            return;
        };
        match db.find_island_by_owner_name(target_name.trim()) {
            Ok(Some(isl)) if isl.allow_visitors => {
                let Some(isl_slot) = rt.slots.slot_for_island(&isl.island_id) else {
                    let msg = format!(
                        "[Visite] {} est actuellement hors ligne — visite disponible dès que son propriétaire se connecte.",
                        isl.name
                    );
                    let _ = player.tell(host, Text::literal(msg));
                    set_toast(rt, uuid, "Île hors ligne.");
                    return;
                };
                if !rt.slots.is_slot_strictly_active(isl_slot) {
                    let _ = player.tell(
                        host,
                        Text::literal(format!(
                            "[Visite] {} est en cours de chargement/fermeture — réessayez dans un instant.",
                            isl.name
                        )),
                    );
                    return;
                }
                let members = db.list_island_members(&isl.island_id).unwrap_or_default();
                let online_players = host.players().server_players();
                let host_p = online_players
                    .iter()
                    .copied()
                    .find(|p| {
                        let u_str = format_uuid_dashed(p.uuid());
                        p.name(&*host)
                            .is_some_and(|n| n.eq_ignore_ascii_case(target_name.trim()))
                            && members.iter().any(|m| m.player_uuid == u_str)
                    })
                    .or_else(|| {
                        online_players
                            .iter()
                            .copied()
                            .find(|p| format_uuid_dashed(p.uuid()) == isl.owner_uuid)
                    })
                    .or_else(|| {
                        online_players.into_iter().find(|p| {
                            let u_str = format_uuid_dashed(p.uuid());
                            members.iter().any(|m| m.player_uuid == u_str)
                        })
                    });
                let Some(host_p) = host_p else {
                    let _ = player.tell(
                        host,
                        Text::literal(format!(
                            "[Visite] Aucun membre de {} n'est en ligne pour accepter votre demande.",
                            isl.name
                        )),
                    );
                    set_toast(rt, uuid, "Aucun membre en ligne pour accepter.");
                    return;
                };
                let fname = player.name(&*host).unwrap_or_else(|| "Engineer".into());
                let hname = host_p.name(&*host).unwrap_or_else(|| target_name.to_owned());
                let tick = rt.tick;
                match rt.social.create_visit_request(
                    uuid,
                    fname.clone(),
                    host_p.uuid(),
                    hname.clone(),
                    isl.island_id.clone(),
                    isl.name.clone(),
                    tick,
                ) {
                    Ok(_) => {
                        let _ = player.tell(host, chat_text::visit_sent_line(&hname, &isl.name));
                        let _ = host_p.tell(host, chat_text::visit_received_line(&fname, &isl.name));
                        let _ = host_p.play_sound(
                            host,
                            "minecraft:block.note_block.pling",
                            SoundSource::Players,
                            0.65,
                            1.2,
                        );
                        set_toast(rt, uuid, format!("Demande de visite envoyée à {hname}."));
                    }
                    Err(e) => {
                        let _ = player.tell(host, Text::literal(format!("[Visite] {e}")));
                        set_toast(rt, uuid, e);
                    }
                }
            }
            Ok(Some(_)) => {
                let _ = player.tell(
                    host,
                    Text::literal(format!("[Visite] L'île de {target_name} est privée.")),
                );
                set_toast(rt, uuid, "Cette île est en mode Privé.");
            }
            _ => {
                let _ = player.tell(
                    host,
                    Text::literal(format!("[Visite] Île de '{target_name}' introuvable.")),
                );
                set_toast(rt, uuid, "Île introuvable.");
            }
        }
    }

    pub(crate) fn social_request_trade(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        rt: &mut FactoryRuntime,
        player: PlayerRef,
        target_name: &str,
    ) {
        let uuid = player.uuid();
        if self.staff.is_quarantined_staff(uuid) {
            let _ = player.tell(host, Text::literal("[Trade] Désactivé en mode /staff ou Admin Lab."));
            return;
        }
        if self.staff.is_eco_frozen(uuid) {
            let _ = player.tell(host, Text::literal("[Trade] Vos échanges économiques sont suspendus."));
            return;
        }
        if !self.staff.inner.lock().unwrap().runtime_config.eco_trade_enabled {
            let _ = player.tell(
                host,
                Text::literal("[Trade] Les échanges sont temporairement suspendus par l'administration."),
            );
            return;
        }
        let from_name = player.name(&*host).unwrap_or_else(|| "Engineer".into());
        let viewer_is_staff = self
            .staff
            .effective_role(uuid, player.permission_level(&*host).unwrap_or(0))
            .is_staff();
        let target_opt = host.players().server_players().into_iter().find(|&p| {
            (!self.staff.is_vanished(p.uuid()) || viewer_is_staff)
                && p.name(&*host)
                    .is_some_and(|n| n.eq_ignore_ascii_case(target_name.trim()))
        });
        let Some(target_p) = target_opt else {
            let _ = player.tell(
                host,
                Text::literal(format!("[Trade] Joueur '{target_name}' hors ligne")),
            );
            set_toast(rt, uuid, format!("{target_name} est hors ligne."));
            return;
        };
        let t_name = target_p.name(&*host).unwrap_or_else(|| target_name.to_owned());
        if check_pvp_combat_locked(host, level, rt, player) {
            return;
        }
        if rt.pvp_combat_remaining_secs(target_p.uuid()) > 0 {
            let _ = player.tell(
                host,
                Text::literal(format!("[Trade] {t_name} est actuellement en combat PvP.")),
            );
            return;
        }
        if rt.social.is_ignoring(target_p.uuid(), uuid) {
            let _ = player.tell(
                host,
                Text::literal(format!("[Trade] {t_name} n'accepte pas vos demandes d'échange.")),
            );
            return;
        }
        let s_dim = player_dim_id(&*host, player);
        let s_pos = EntityRef::from(player).position(&*host).unwrap_or([0.0; 3]);
        let s_bp = [s_pos[0].floor() as i32, s_pos[1].floor() as i32, s_pos[2].floor() as i32];
        let t_dim = player_dim_id(&*host, target_p);
        let t_pos = EntityRef::from(target_p).position(&*host).unwrap_or([0.0; 3]);
        let t_bp = [t_pos[0].floor() as i32, t_pos[1].floor() as i32, t_pos[2].floor() as i32];
        if multiplayer::is_pvp_allowed_in(&s_dim, s_bp, rt.wilds_seed())
            || multiplayer::is_pvp_allowed_in(&t_dim, t_bp, rt.wilds_seed())
            || s_dim == DIM_WILDS_TRANSIT
            || t_dim == DIM_WILDS_TRANSIT
        {
            let _ = player.tell(
                host,
                Text::literal("[Trade] Les échanges sont bloqués en zone PvP Wilds ou Transit."),
            );
            return;
        }
        let res = self
            .trades
            .lock()
            .unwrap()
            .request_trade(uuid, from_name.clone(), target_p.uuid(), t_name.clone());
        match res {
            Ok(_) => {
                let _ = player.tell(host, chat_text::trade_sent_line(&t_name));
                let _ = target_p.tell(host, chat_text::trade_received_line(&from_name));
                let _ = target_p.play_sound(
                    host,
                    "minecraft:block.note_block.pling",
                    SoundSource::Players,
                    0.65,
                    1.2,
                );
                set_toast(rt, uuid, format!("Demande d'échange envoyée à {t_name}."));
            }
            Err(e) => {
                let _ = player.tell(host, Text::literal(format!("[Trade] {e}")));
                set_toast(rt, uuid, e);
            }
        }
    }

    pub(crate) fn social_create_coop_invite(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        rt: &mut FactoryRuntime,
        player: PlayerRef,
    ) {
        let uuid = player.uuid();
        let uuid_str = format_uuid_dashed(uuid);
        let pname = player.name(&*host).unwrap_or_else(|| "Engineer".into());
        if let Some(db) = shared_world_db()
            && let Ok((isl, _)) = db.ensure_player_island(&uuid_str, &pname)
        {
            match db.create_coop_invite(&isl.island_id, &uuid_str, 4, 24 * 3600) {
                Ok(code) => {
                    let members: Vec<(String, String)> = db
                        .list_island_members(&isl.island_id)
                        .unwrap_or_default()
                        .into_iter()
                        .map(|m| (m.display_name, m.role.as_str().to_owned()))
                        .collect();
                    grant_modded_achievement(host, level, rt, player, "baf2:first_coop");
                    let _ = player.tell(host, chat_text::coop_invite_line(&code, &members));
                    set_toast(rt, uuid, format!("Code Co-op créé dans le chat : {code}"));
                }
                Err(e) => {
                    let _ = player.tell(host, Text::literal(format!("[Co-op] {e}")));
                    set_toast(rt, uuid, e);
                }
            }
        }
    }

    pub(crate) fn social_kick_coop_member(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        rt: &mut FactoryRuntime,
        player: PlayerRef,
        target_name: &str,
    ) {
        let uuid = player.uuid();
        let uuid_str = format_uuid_dashed(uuid);
        if let Some(db) = shared_world_db()
            && let Ok(Some(isl)) = db.find_primary_island_for_player(&uuid_str)
        {
            match db.kick_coop_member_returning_uuid(&isl.island_id, &uuid_str, target_name) {
                Ok(Some(kicked_uuid_str)) => {
                    if let Some(kicked_u128) = parse_uuid_dashed(&kicked_uuid_str) {
                        let kicked_player = host.player(kicked_u128);
                        let kicked_pname = kicked_player
                            .and_then(|p| p.name(&*host))
                            .unwrap_or_else(|| target_name.to_owned());
                        let fallback_isl = db
                            .ensure_player_island(&kicked_uuid_str, &kicked_pname)
                            .ok()
                            .map(|(r, _)| r);
                        let old_slot = rt.slots.slot_for_island(&isl.island_id);
                        let _ = Self::detach_member_from_slots(host, rt, &kicked_uuid_str);
                        host.close_menu(kicked_u128);
                        rt.open_modals.remove(&kicked_u128);
                        rt.open_machine_pos.remove(&kicked_u128);
                        if let Some(ref fb) = fallback_isl {
                            rt.player_home_island.insert(kicked_u128, fb.island_id.clone());
                            if let Ok(mut map) = self.online_players.lock()
                                && let Some(entry) = map.get_mut(&kicked_u128)
                            {
                                entry.1 = fb.island_id.clone();
                            }
                        } else {
                            rt.player_home_island.remove(&kicked_u128);
                        }
                        if let Some(kp) = kicked_player {
                            let on_old_island = player_dim_id(&*host, kp) == DIM_ISLANDS
                                && old_slot.is_some_and(|s| {
                                    EntityRef::from(kp).position(&*host).is_some_and(|p| {
                                        s.contains_xz([
                                            p[0].floor() as i32,
                                            p[1].floor() as i32,
                                            p[2].floor() as i32,
                                        ])
                                    })
                                });
                            let _ = kp.tell(
                                host,
                                Text::literal(format!(
                                    "[Co-op] Vous avez été retiré de l'île {}.",
                                    isl.name
                                )),
                            );
                            if on_old_island {
                                self.execute_teleport_home_now(host, level, rt, kp);
                            } else {
                                push_hud_sync(host, level, rt, kp);
                            }
                        }
                    }
                    let _ = player.tell(
                        host,
                        Text::literal(format!("[Co-op] {target_name} retiré de {}", isl.name)),
                    );
                    set_toast(rt, uuid, format!("{target_name} retiré du Co-op."));
                }
                Ok(None) => {
                    let _ = player.tell(
                        host,
                        Text::literal(format!("[Co-op] Membre '{target_name}' introuvable")),
                    );
                }
                Err(e) => {
                    let _ = player.tell(host, Text::literal(format!("[Co-op] {e}")));
                }
            }
        }
    }

    pub(crate) fn social_toggle_ignore(
        &self,
        host: &mut dyn ServerHost,
        rt: &mut FactoryRuntime,
        player: PlayerRef,
        target_name: &str,
    ) {
        let uuid = player.uuid();
        let trimmed = target_name.trim();
        let target_opt = host.players().server_players().into_iter().find(|&p| {
            p.name(&*host)
                .is_some_and(|n| n.eq_ignore_ascii_case(trimmed))
        });
        let display_target = target_opt
            .and_then(|p| p.name(&*host))
            .unwrap_or_else(|| trimmed.to_owned());
        let uuid_str = format_uuid_dashed(uuid);
        let currently_ignored = target_opt.is_some_and(|tp| rt.social.is_ignoring(uuid, tp.uuid()))
            || shared_world_db()
                .and_then(|db| db.list_player_ignore_names(&uuid_str).ok())
                .is_some_and(|names| names.iter().any(|n| n.eq_ignore_ascii_case(&display_target)));

        if currently_ignored {
            if let Some(tp) = target_opt {
                rt.social.unignore_player(uuid, tp.uuid());
            }
            if let Some(db) = shared_world_db()
                && let Ok(Some(rem_uuid)) = db.remove_player_ignore_by_name(&uuid_str, &display_target)
                && let Some(rem_u128) = parse_uuid_dashed(&rem_uuid)
            {
                rt.social.unignore_player(uuid, rem_u128);
            }
            let _ = player.tell(
                host,
                Text::literal(format!("[Social] {display_target} n'est plus ignoré.")),
            );
            set_toast(rt, uuid, format!("{display_target} n'est plus ignoré."));
        } else if let Some(tp) = target_opt {
            if tp.uuid() == uuid {
                set_toast(rt, uuid, "Vous ne pouvez pas vous ignorer vous-même.");
                return;
            }
            if rt.social.ignore_player(uuid, tp.uuid()) {
                if let Some(db) = shared_world_db() {
                    let _ = db.add_player_ignore(&uuid_str, &format_uuid_dashed(tp.uuid()), &display_target);
                }
                let _ = player.tell(
                    host,
                    Text::literal(format!(
                        "[Social] {display_target} est désormais ignoré (chat, MP, /trade, /tpa, /visit bloqués)."
                    )),
                );
                set_toast(rt, uuid, format!("{display_target} ignoré."));
            }
        } else {
            set_toast(rt, uuid, format!("{display_target} est hors ligne."));
        }
    }

    pub(crate) fn social_set_island_privacy(
        &self,
        host: &mut dyn ServerHost,
        _level: LevelRef,
        rt: &mut FactoryRuntime,
        player: PlayerRef,
        allow: bool,
    ) {
        let uuid = player.uuid();
        let uuid_str = format_uuid_dashed(uuid);
        if let Some(db) = shared_world_db()
            && let Ok(Some(isl)) = db.find_primary_island_for_player(&uuid_str)
        {
            match db.set_island_allow_visitors(&isl.island_id, &uuid_str, allow) {
                Ok(true) => {
                    if !allow {
                        let cancelled = rt.social.cancel_visits_for_island(&isl.island_id);
                        for req in cancelled {
                            if let Some(rp) = host.player(req.requester) {
                                let _ = rp.tell(
                                    host,
                                    Text::literal(format!(
                                        "[Visite] {} est passée en mode Privé : demande annulée.",
                                        req.island_name
                                    )),
                                );
                            }
                        }
                    }
                    let msg = if allow {
                        "[Île] Visites publiques activées (lecture seule anti-grief)"
                    } else {
                        "[Île] Île passée en mode Privé (visiteurs bloqués)"
                    };
                    let _ = player.tell(host, Text::literal(msg));
                    set_toast(
                        rt,
                        uuid,
                        if allow { "Île ouverte aux demandes de visite." } else { "Île passée en mode Privé." },
                    );
                }
                Ok(false) => {
                    let _ = player.tell(
                        host,
                        Text::literal("[Île] Seul le propriétaire peut modifier la confidentialité de l'île."),
                    );
                }
                Err(e) => {
                    let _ = player.tell(host, Text::literal(format!("[Île] {e}")));
                }
            }
        }
    }

    pub(crate) fn social_submit_report(
        &self,
        host: &mut dyn ServerHost,
        player: PlayerRef,
        target_name: &str,
        reason: &str,
    ) -> Result<i64, String> {
        let uuid = player.uuid();
        let pname = player.name(&*host).unwrap_or_else(|| "Engineer".into());
        let tname = target_name.trim();
        let clean_reason: String = reason.trim().chars().take(240).collect();
        if tname.is_empty() || clean_reason.len() < 4 {
            return Err("Usage : /report <joueur> <motif détaillé>".to_owned());
        }
        let target_p = host.players().server_players().into_iter().find(|&p| {
            p.name(&*host)
                .is_some_and(|n| n.eq_ignore_ascii_case(tname))
        });
        let target_uuid_str = target_p.map(|p| format_uuid_dashed(p.uuid()));
        let evidence = target_p
            .and_then(|tp| {
                self.staff
                    .inner
                    .lock()
                    .ok()
                    .map(|g| g.chat_mod.recent_evidence(tp.uuid()))
            })
            .unwrap_or_default();
        let evidence_json = serde_json::to_string(&evidence).unwrap_or_else(|_| "[]".into());
        let reporter_uuid = format_uuid_dashed(uuid);
        let Some(db) = shared_world_db() else {
            return Err("Base indisponible".to_owned());
        };
        let rid = db.insert_in_game_report(
            &reporter_uuid,
            &pname,
            target_uuid_str.as_deref(),
            tname,
            &clean_reason,
            &evidence_json,
        )?;
        self.staff.bump_open_reports_cached();
        let _ = player.tell(
            host,
            Text::literal(format!(
                "[Signalement #{rid}] Merci ! Votre signalement contre {tname} a été transmis à l'équipe de modération."
            )),
        );
        let alert = format!(
            "[Staff · Signalement #{rid}] {pname} signale {tname} : {clean_reason} ({} msg chat capturés)",
            evidence.len()
        );
        for p in host.players().server_players() {
            let hp = p.permission_level(&*host).unwrap_or(0);
            if self.staff.effective_role(p.uuid(), hp).is_staff() {
                let _ = p.tell(host, Text::literal(alert.clone()));
            }
        }
        Ok(rid)
    }

}
