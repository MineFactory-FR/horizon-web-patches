//! Server-side chat moderation & evidence buffer (`ADR-0018`, Lot D).
//!
//! Enforces in `Hooks::server_chat`:
//! - Active mute (`muted_until` synced from Velocity HMAC & `/internal/staff/enforce-sanction`)
//! - Dynamic `chat.slowmode_secs` (exempts Staff)
//! - Anti-spam burst guard (`5` messages in `5 s`, exempts Staff)
//! - Light external link / invite filter for non-staff players
//! - Per-player 15-line recent chat ring buffer attached to `/report <player> <reason>`
//! - Structured JSON stdout logging for VictoriaLogs (`stream=chat`) & Prometheus counters.

use horizon_baf2_proto::StaffRole;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};

const BURST_WINDOW_SECS: i64 = 5;
const BURST_MAX_MESSAGES: usize = 5;
const EVIDENCE_RING_LEN: usize = 15;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChatDecision {
    Allow,
    Block { reason: String, category: &'static str },
}

#[derive(Default)]
pub struct ChatModerationState {
    recent_timestamps: HashMap<u128, VecDeque<i64>>,
    last_message_at: HashMap<u128, i64>,
    evidence_ring: HashMap<u128, VecDeque<(i64, String)>>,
    pub messages_total: AtomicU64,
    pub blocked_total: AtomicU64,
}

impl ChatModerationState {
    #[allow(clippy::too_many_arguments)]
    pub fn evaluate_message(
        &mut self,
        player_uuid: u128,
        username: &str,
        role: StaffRole,
        muted_until: Option<Option<i64>>,
        slowmode_secs: u64,
        raw_text: &str,
        now_unix: i64,
    ) -> ChatDecision {
        // 1. Active mute check (always applies to non-Admin)
        if !role.is_admin()
            && let Some(until_opt) = muted_until
        {
            match until_opt {
                None => {
                    self.blocked_total.fetch_add(1, Ordering::Relaxed);
                    return ChatDecision::Block {
                        reason: "[Modération] Vous êtes actuellement réduit au silence (mute permanent).".into(),
                        category: "muted",
                    };
                }
                Some(until) if until > now_unix => {
                    let rem = (until - now_unix).max(1);
                    let mins = rem / 60;
                    let secs = rem % 60;
                    self.blocked_total.fetch_add(1, Ordering::Relaxed);
                    return ChatDecision::Block {
                        reason: if mins > 0 {
                            format!("[Modération] Vous êtes mute pour encore {mins}m {secs}s.")
                        } else {
                            format!("[Modération] Vous êtes mute pour encore {secs}s.")
                        },
                        category: "muted",
                    };
                }
                Some(_) => {}
            }
        }

        // Staff (Moderator & Admin) bypass slowmode, anti-spam burst, and link filter
        if !role.is_staff() {
            // 2. Dynamic slowmode
            if slowmode_secs > 0
                && let Some(&last_ts) = self.last_message_at.get(&player_uuid)
            {
                let elapsed = now_unix.saturating_sub(last_ts);
                if elapsed < slowmode_secs as i64 {
                    let wait = (slowmode_secs as i64 - elapsed).max(1);
                    self.blocked_total.fetch_add(1, Ordering::Relaxed);
                    return ChatDecision::Block {
                        reason: format!("[Chat] Mode lent actif : patientez encore {wait}s."),
                        category: "slowmode",
                    };
                }
            }

            // 3. Anti-spam burst (5 msgs / 5s)
            let burst = self.recent_timestamps.entry(player_uuid).or_default();
            while burst
                .front()
                .is_some_and(|&ts| now_unix.saturating_sub(ts) >= BURST_WINDOW_SECS)
            {
                burst.pop_front();
            }
            if burst.len() >= BURST_MAX_MESSAGES {
                self.blocked_total.fetch_add(1, Ordering::Relaxed);
                return ChatDecision::Block {
                    reason: "[Chat] Anti-spam : ralentissez vos messages.".into(),
                    category: "spam_burst",
                };
            }

            // 4. Light external link / invite filter
            if contains_blocked_external_link(raw_text) {
                self.blocked_total.fetch_add(1, Ordering::Relaxed);
                return ChatDecision::Block {
                    reason: "[Chat] Les liens externes et invitations ne sont pas autorisés dans le chat public.".into(),
                    category: "link_filter",
                };
            }

            burst.push_back(now_unix);
        }

        self.last_message_at.insert(player_uuid, now_unix);
        // Prune stale chat evidence entries (> 1 hour) and cap distinct players to bound RAM.
        const EVIDENCE_TTL_SECS: i64 = 3600;
        const MAX_EVIDENCE_PLAYERS: usize = 512;
        if self.evidence_ring.len() >= MAX_EVIDENCE_PLAYERS
            && !self.evidence_ring.contains_key(&player_uuid)
        {
            self.evidence_ring.retain(|_, r| {
                r.back()
                    .is_some_and(|(ts, _)| now_unix.saturating_sub(*ts) < EVIDENCE_TTL_SECS)
            });
            while self.evidence_ring.len() >= MAX_EVIDENCE_PLAYERS {
                if let Some(oldest) = self
                    .evidence_ring
                    .iter()
                    .min_by_key(|(_, r)| r.back().map_or(0, |(ts, _)| *ts))
                    .map(|(&u, _)| u)
                {
                    self.evidence_ring.remove(&oldest);
                } else {
                    break;
                }
            }
        }
        let ring = self.evidence_ring.entry(player_uuid).or_default();
        while ring
            .front()
            .is_some_and(|(ts, _)| now_unix.saturating_sub(*ts) >= EVIDENCE_TTL_SECS)
        {
            ring.pop_front();
        }
        if ring.len() >= EVIDENCE_RING_LEN {
            ring.pop_front();
        }
        ring.push_back((now_unix, raw_text.chars().take(240).collect()));
        self.messages_total.fetch_add(1, Ordering::Relaxed);

        log::info!(
            target: "minefactory_chat",
            "{}",
            serde_json::json!({
                "stream": "chat",
                "player_uuid": crate::format_uuid_dashed(player_uuid),
                "username": username,
                "role": role.as_str(),
                "message": raw_text.chars().take(256).collect::<String>(),
                "ts": now_unix,
            })
        );

        ChatDecision::Allow
    }

    pub fn recent_evidence(&self, player_uuid: u128) -> Vec<serde_json::Value> {
        self.evidence_ring
            .get(&player_uuid)
            .map(|ring| {
                ring.iter()
                    .map(|(ts, msg)| serde_json::json!({ "ts": ts, "text": msg }))
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn clear_player(&mut self, player_uuid: u128) {
        self.recent_timestamps.remove(&player_uuid);
        self.last_message_at.remove(&player_uuid);
        let now = crate::world_db::unix_now();
        self.evidence_ring.retain(|_, r| {
            r.back()
                .is_some_and(|(ts, _)| now.saturating_sub(*ts) < 3600)
        });
    }
}

const OFFICIAL_DISCORD_INVITE_CODE: &str = "csyzd2wrbz";

fn is_official_discord_invite(after_prefix: &str) -> bool {
    let code: String = after_prefix
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    code == OFFICIAL_DISCORD_INVITE_CODE
}

fn is_allowed_host(authority: &str) -> bool {
    // Strip optional RFC 3986 `userinfo@` prefix so `https://minefactory.fr@evil.com` CANNOT
    // masquerade as `minefactory.fr`!
    let host_part = authority.rsplit('@').next().unwrap_or("");
    let clean = host_part
        .split(':')
        .next()
        .unwrap_or("")
        .trim_end_matches(['.', ',', '!', '?', ';', ')', ']', '>']);
    clean == "minefactory.fr" || clean.ends_with(".minefactory.fr")
}

const BLOCKED_SHORTENER_DOMAINS: &[&str] = &[
    "bit.ly/",
    "tinyurl.com/",
    "t.co/",
    "cutt.ly/",
    "rb.gy/",
    "is.gd/",
    "ow.ly/",
    "rebrand.ly/",
    "shorturl.at/",
    "grabify.link/",
    "iplogger.org/",
    "bitly.com/",
];

fn contains_blocked_external_link(raw: &str) -> bool {
    let low = raw.to_ascii_lowercase();
    for shortener in BLOCKED_SHORTENER_DOMAINS {
        if low.contains(shortener) {
            return true;
        }
    }
    for invite_prefix in ["discord.gg/", "discord.com/invite/"] {
        let mut rest = low.as_str();
        while let Some(idx) = rest.find(invite_prefix) {
            let after = &rest[idx + invite_prefix.len()..];
            if !is_official_discord_invite(after) {
                return true;
            }
            rest = after;
        }
    }
    for scheme in ["http://", "https://", "www."] {
        let mut rest = low.as_str();
        while let Some(idx) = rest.find(scheme) {
            let after = &rest[idx + scheme.len()..];
            let authority: String = after
                .chars()
                .take_while(|c| !c.is_whitespace() && *c != '/' && *c != '?' && *c != '#')
                .collect();
            let has_userinfo = authority.contains('@');
            let host = authority.rsplit('@').next().unwrap_or("");
            let is_official_discord_url = !has_userinfo
                && ((host == "discord.gg"
                    && after
                        .strip_prefix("discord.gg/")
                        .is_some_and(is_official_discord_invite))
                    || ((host == "discord.com" || host == "www.discord.com")
                        && after
                            .strip_prefix(&format!("{host}/invite/"))
                            .is_some_and(is_official_discord_invite)));
            if has_userinfo || (!is_allowed_host(&authority) && !is_official_discord_url) {
                return true;
            }
            rest = after;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_mute_slowmode_antispam_and_link_filter() {
        let mut cm = ChatModerationState::default();
        let u = 42u128;

        // Muted player blocked
        let d = cm.evaluate_message(u, "Bob", StaffRole::Player, Some(Some(1100)), 0, "hello", 1000);
        assert!(matches!(d, ChatDecision::Block { category: "muted", .. }));

        // Slowmode enforced for player, bypassed for Moderator
        assert_eq!(
            cm.evaluate_message(u, "Bob", StaffRole::Player, None, 5, "msg 1", 1000),
            ChatDecision::Allow
        );
        assert!(matches!(
            cm.evaluate_message(u, "Bob", StaffRole::Player, None, 5, "msg 2", 1002),
            ChatDecision::Block { category: "slowmode", .. }
        ));
        assert_eq!(
            cm.evaluate_message(u, "Mod", StaffRole::Moderator, None, 5, "staff msg", 1002),
            ChatDecision::Allow
        );

        // External link & lookalike domain blocked, minefactory.fr & official Minefactory Discord allowed
        assert!(matches!(
            cm.evaluate_message(u, "Bob", StaffRole::Player, None, 0, "join https://evil.example/free", 1010),
            ChatDecision::Block { category: "link_filter", .. }
        ));
        assert!(matches!(
            cm.evaluate_message(u, "Bob", StaffRole::Player, None, 0, "phish https://evilminefactory.fr/login", 1010),
            ChatDecision::Block { category: "link_filter", .. }
        ));
        assert!(matches!(
            cm.evaluate_message(u, "Bob", StaffRole::Player, None, 0, "venez discord.gg/spam123", 1010),
            ChatDecision::Block { category: "link_filter", .. }
        ));
        assert!(matches!(
            cm.evaluate_message(u, "Bob", StaffRole::Player, None, 0, "https://discord.gg/CSyzd2wRBZfake", 1010),
            ChatDecision::Block { category: "link_filter", .. }
        ));
        // Anti-phishing: RFC 3986 `@` userinfo bypass and bare URL shorteners MUST be blocked
        assert!(matches!(
            cm.evaluate_message(u, "Bob", StaffRole::Player, None, 0, "check https://minefactory.fr@evil.com/steal", 1010),
            ChatDecision::Block { category: "link_filter", .. }
        ));
        assert!(matches!(
            cm.evaluate_message(u, "Bob", StaffRole::Player, None, 0, "free loot bit.ly/scam123", 1010),
            ChatDecision::Block { category: "link_filter", .. }
        ));
        assert!(matches!(
            cm.evaluate_message(u, "Bob", StaffRole::Player, None, 0, "grabify.link/xyz", 1010),
            ChatDecision::Block { category: "link_filter", .. }
        ));
        assert_eq!(
            cm.evaluate_message(u, "Bob", StaffRole::Player, None, 0, "wiki https://minefactory.fr/wiki", 1010),
            ChatDecision::Allow
        );
        assert_eq!(
            cm.evaluate_message(u, "Bob", StaffRole::Player, None, 0, "rejoins https://discord.gg/CSyzd2wRBZ !", 1016),
            ChatDecision::Allow
        );
        assert_eq!(
            cm.evaluate_message(u, "Bob", StaffRole::Player, None, 0, "discord.gg/CSyzd2wRBZ", 1022),
            ChatDecision::Allow
        );

        // Burst guard blocks 6th message within 5s
        let mut cm2 = ChatModerationState::default();
        for i in 0..5 {
            assert_eq!(
                cm2.evaluate_message(u, "Spammer", StaffRole::Player, None, 0, &format!("hi {i}"), 2000),
                ChatDecision::Allow
            );
        }
        assert!(matches!(
            cm2.evaluate_message(u, "Spammer", StaffRole::Player, None, 0, "hi 5", 2001),
            ChatDecision::Block { category: "spam_burst", .. }
        ));
        assert_eq!(cm2.recent_evidence(u).len(), 5);
    }
}
