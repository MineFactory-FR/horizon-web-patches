//! Atomic P2P Direct Trade state machine (`ADR-0003` Phase 4).
//!
//! Guarantees zero item duplication:
//! - Both players must explicitly lock/confirm their offered items
//! - Any modification to either offer resets BOTH locks (`confirmed_a = false, confirmed_b = false`)
//! - On finalize, server verifies both players still hold the exact offered items, swaps atomically,
//!   and commits an immutable record in `baf2-world.sqlite` (`trade_ledger`)
//! - On cancel or player disconnect, session is aborted immediately with zero item mutation

use crate::world_db::{RecoveryItem, WorldDb, unix_now};
use std::collections::HashMap;

/// Pending `/trade` invite expiration (`60 s`, `P0-24` anti-trade-lock DoS).
pub const TRADE_PENDING_TTL_SECS: i64 = 60;
/// Active idle `/trade` session expiration (`180 s`, `P0-24`).
pub const TRADE_ACTIVE_IDLE_TTL_SECS: i64 = 180;
/// Hard maximum lifetime of any `/trade` session (`600 s`, `P0-24`).
pub const TRADE_MAX_LIFETIME_SECS: i64 = 600;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TradeStatus {
    PendingAccept,
    Active,
}

#[derive(Clone, Debug)]
pub struct TradeSession {
    pub trade_id: String,
    pub player_a: u128,
    pub player_a_name: String,
    pub player_b: u128,
    pub player_b_name: String,
    pub offers_a: Vec<RecoveryItem>,
    pub offers_b: Vec<RecoveryItem>,
    pub confirmed_a: bool,
    pub confirmed_b: bool,
    pub status: TradeStatus,
    pub created_at: i64,
    pub last_activity_at: i64,
}

#[derive(Default)]
pub struct TradeManager {
    sessions: HashMap<String, TradeSession>,
    player_to_trade: HashMap<u128, String>,
    seq: u64,
}

impl TradeManager {
    /// Purges expired pending (`60 s`) and idle active (`180 s`) trade sessions so a player can
    /// never permanently lock another player out of trading (`P0-24`).
    pub fn gc_expired(&mut self, now_unix: i64) -> Vec<TradeSession> {
        let expired_ids: Vec<String> = self
            .sessions
            .iter()
            .filter_map(|(tid, sess)| {
                let ttl = match sess.status {
                    TradeStatus::PendingAccept => TRADE_PENDING_TTL_SECS,
                    TradeStatus::Active => TRADE_ACTIVE_IDLE_TTL_SECS,
                };
                (now_unix.saturating_sub(sess.last_activity_at) >= ttl
                    || now_unix.saturating_sub(sess.created_at) >= TRADE_MAX_LIFETIME_SECS)
                    .then(|| tid.clone())
            })
            .collect();
        let mut expired = Vec::with_capacity(expired_ids.len());
        for tid in expired_ids {
            if let Some(sess) = self.sessions.remove(&tid) {
                self.player_to_trade.remove(&sess.player_a);
                self.player_to_trade.remove(&sess.player_b);
                expired.push(sess);
            }
        }
        expired
    }

    pub fn request_trade(
        &mut self,
        from: u128,
        from_name: String,
        to: u128,
        to_name: String,
    ) -> Result<String, String> {
        let now = unix_now();
        self.gc_expired(now);
        if from == to {
            return Err("Impossible d'échanger avec soi-même".into());
        }
        if self.player_to_trade.contains_key(&from) {
            return Err("Vous avez déjà un échange en cours (/trade_cancel)".into());
        }
        if self.player_to_trade.contains_key(&to) {
            return Err(format!("{to_name} est déjà dans un échange"));
        }
        self.seq += 1;
        let trade_id = format!("trd_{}_{}", now, self.seq);
        let session = TradeSession {
            trade_id: trade_id.clone(),
            player_a: from,
            player_a_name: from_name,
            player_b: to,
            player_b_name: to_name,
            offers_a: Vec::new(),
            offers_b: Vec::new(),
            confirmed_a: false,
            confirmed_b: false,
            status: TradeStatus::PendingAccept,
            created_at: now,
            last_activity_at: now,
        };
        self.player_to_trade.insert(from, trade_id.clone());
        self.player_to_trade.insert(to, trade_id.clone());
        self.sessions.insert(trade_id.clone(), session);
        Ok(trade_id)
    }

    pub fn accept_trade(&mut self, player: u128) -> Result<&TradeSession, String> {
        let now = unix_now();
        self.gc_expired(now);
        let tid = self
            .player_to_trade
            .get(&player)
            .cloned()
            .ok_or_else(|| "Aucune demande d'échange en attente".to_owned())?;
        let sess = self
            .sessions
            .get_mut(&tid)
            .ok_or_else(|| "Session d'échange introuvable".to_owned())?;
        if sess.player_b != player {
            return Err("En attente de l'acceptation de l'autre joueur".into());
        }
        sess.status = TradeStatus::Active;
        sess.last_activity_at = now;
        Ok(sess)
    }

    /// Returns the cumulative quantity of `item_id` already offered by `player` in their active trade.
    pub fn offered_count(&self, player: u128, item_id: &str) -> u32 {
        let Some(tid) = self.player_to_trade.get(&player) else {
            return 0;
        };
        let Some(sess) = self.sessions.get(tid) else {
            return 0;
        };
        let list = if sess.player_a == player {
            &sess.offers_a
        } else {
            &sess.offers_b
        };
        list.iter()
            .find(|i| i.item_id == item_id)
            .map(|i| i.count)
            .unwrap_or(0)
    }

    pub fn add_offer(
        &mut self,
        player: u128,
        item_id: String,
        count: u32,
    ) -> Result<&TradeSession, String> {
        let now = unix_now();
        self.gc_expired(now);
        if count == 0 {
            return Err("Quantité invalide".into());
        }
        let tid = self
            .player_to_trade
            .get(&player)
            .cloned()
            .ok_or_else(|| "Aucun échange actif".to_owned())?;
        let sess = self
            .sessions
            .get_mut(&tid)
            .ok_or_else(|| "Session d'échange introuvable".to_owned())?;
        if sess.status != TradeStatus::Active {
            return Err("L'échange n'a pas encore été accepté (/trade_accept)".into());
        }
        let list = if sess.player_a == player {
            &mut sess.offers_a
        } else {
            &mut sess.offers_b
        };
        if let Some(existing) = list.iter_mut().find(|i| i.item_id == item_id) {
            existing.count = existing.count.saturating_add(count);
        } else {
            if list.len() >= 12 {
                return Err("Maximum 12 lignes d'items par échange".into());
            }
            list.push(RecoveryItem { item_id, count });
        }
        // Anti-scam invariant: ANY change resets both confirmations!
        sess.confirmed_a = false;
        sess.confirmed_b = false;
        sess.last_activity_at = now;
        Ok(sess)
    }

    /// Marks `player` as confirmed. If BOTH players are now confirmed, removes and returns the
    /// finalized `TradeSession` ready for atomic inventory swap + `trade_ledger` commit.
    pub fn confirm(&mut self, player: u128) -> Result<Option<TradeSession>, String> {
        let now = unix_now();
        self.gc_expired(now);
        let tid = self
            .player_to_trade
            .get(&player)
            .cloned()
            .ok_or_else(|| "Aucun échange actif".to_owned())?;
        let ready = {
            let sess = self
                .sessions
                .get_mut(&tid)
                .ok_or_else(|| "Session introuvable".to_owned())?;
            if sess.status != TradeStatus::Active {
                return Err("L'échange doit d'abord être accepté".into());
            }
            if sess.offers_a.is_empty() && sess.offers_b.is_empty() {
                return Err(
                    "Ajoutez au moins un item avant de confirmer (/trade_add <qte>)".into(),
                );
            }
            if sess.player_a == player {
                sess.confirmed_a = true;
            } else if sess.player_b == player {
                sess.confirmed_b = true;
            }
            sess.last_activity_at = now;
            sess.confirmed_a && sess.confirmed_b
        };
        if ready {
            let sess = self.sessions.remove(&tid).unwrap();
            self.player_to_trade.remove(&sess.player_a);
            self.player_to_trade.remove(&sess.player_b);
            Ok(Some(sess))
        } else {
            Ok(None)
        }
    }

    /// Cancels any active/pending trade involving `player` (called on `/trade cancel` or disconnect).
    pub fn cancel_for_player(&mut self, player: u128) -> Option<TradeSession> {
        let tid = self.player_to_trade.remove(&player)?;
        let sess = self.sessions.remove(&tid)?;
        self.player_to_trade.remove(&sess.player_a);
        self.player_to_trade.remove(&sess.player_b);
        Some(sess)
    }

    #[allow(dead_code)]
    pub fn active_session(&self, player: u128) -> Option<&TradeSession> {
        let tid = self.player_to_trade.get(&player)?;
        self.sessions.get(tid)
    }
}

/// Outcome of [`execute_atomic_trade`] distinguishing pre-swap aborts (nothing mutated)
/// from post-swap ledger write errors (swap already completed cleanly, `P0-24`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TradeExecError {
    /// Verification failed before any inventory mutation; trade safely aborted.
    Aborted(String),
    /// Inventory swap completed cleanly, but SQLite audit ledger write returned an error.
    SwapDoneLedgerError(String),
}

/// Executes an atomic verified swap using a single caller-supplied closure that validates
/// both inventories and applies the swap atomically, then records the completed swap in
/// `baf2-world.sqlite` (`trade_ledger`).
pub fn execute_atomic_trade<FSwap>(
    db: &WorldDb,
    session: &TradeSession,
    player_a_uuid: &str,
    player_b_uuid: &str,
    verify_and_swap: FSwap,
) -> Result<(), TradeExecError>
where
    FSwap: FnOnce(&[RecoveryItem], &[RecoveryItem]) -> Result<(), String>,
{
    verify_and_swap(&session.offers_a, &session.offers_b).map_err(TradeExecError::Aborted)?;
    db.record_trade_completed(
        &session.trade_id,
        player_a_uuid,
        player_b_uuid,
        &session.offers_a,
        &session.offers_b,
    )
    .map_err(TradeExecError::SwapDoneLedgerError)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn trade_anti_scam_and_atomic_swap_with_disconnect_safety() {
        let dir = std::env::temp_dir().join(format!("baf2-trade-test-{}", unix_now()));
        let _ = std::fs::remove_dir_all(&dir);
        let db = WorldDb::open(dir.join("world.sqlite")).unwrap();

        let mut mgr = TradeManager::default();
        let a = 1u128;
        let b = 2u128;
        let _tid = mgr.request_trade(a, "Alice".into(), b, "Bob".into()).unwrap();
        // Cannot add offer before accept
        assert!(mgr.add_offer(a, "baf2:iron_plate".into(), 10).is_err());

        mgr.accept_trade(b).unwrap();
        mgr.add_offer(a, "baf2:iron_plate".into(), 10).unwrap();
        mgr.add_offer(b, "baf2:copper_wire".into(), 20).unwrap();

        // Alice confirms -> not ready yet
        assert!(mgr.confirm(a).unwrap().is_none());
        // Bob edits offer -> MUST reset Alice's confirmation (anti-scam!)
        let sess_ref = mgr.add_offer(b, "baf2:motor".into(), 1).unwrap();
        assert!(!sess_ref.confirmed_a);
        assert!(!sess_ref.confirmed_b);

        // Both confirm -> returns finalized session
        assert!(mgr.confirm(a).unwrap().is_none());
        let finalized = mgr.confirm(b).unwrap().expect("both confirmed");

        let mut inv_a: BTreeMap<String, u32> = [("baf2:iron_plate".into(), 15)].into();
        let mut inv_b: BTreeMap<String, u32> = [
            ("baf2:copper_wire".into(), 20),
            ("baf2:motor".into(), 2),
        ]
        .into();

        execute_atomic_trade(
            &db,
            &finalized,
            "11111111-1111-4111-8111-111111111111",
            "22222222-2222-4222-8222-222222222222",
            |oa, ob| {
                for item in oa {
                    if inv_a.get(&item.item_id).copied().unwrap_or(0) < item.count {
                        return Err("insufficient A".into());
                    }
                }
                for item in ob {
                    if inv_b.get(&item.item_id).copied().unwrap_or(0) < item.count {
                        return Err("insufficient B".into());
                    }
                }
                for item in oa {
                    *inv_a.get_mut(&item.item_id).unwrap() -= item.count;
                    *inv_b.entry(item.item_id.clone()).or_insert(0) += item.count;
                }
                for item in ob {
                    *inv_b.get_mut(&item.item_id).unwrap() -= item.count;
                    *inv_a.entry(item.item_id.clone()).or_insert(0) += item.count;
                }
                Ok(())
            },
        )
        .unwrap();

        assert_eq!(inv_a.get("baf2:iron_plate"), Some(&5));
        assert_eq!(inv_a.get("baf2:copper_wire"), Some(&20));
        assert_eq!(inv_a.get("baf2:motor"), Some(&1));
        assert_eq!(inv_b.get("baf2:iron_plate"), Some(&10));
        assert_eq!(inv_b.get("baf2:copper_wire"), Some(&0));
        assert_eq!(inv_b.get("baf2:motor"), Some(&1));

        let ledger = db.list_recent_trades(5).unwrap();
        assert_eq!(ledger.len(), 1);
        assert_eq!(ledger[0].status, "completed");

        // Disconnect safety: cancelling active trade cleans both players
        mgr.request_trade(a, "Alice".into(), b, "Bob".into()).unwrap();
        mgr.accept_trade(b).unwrap();
        // P0-24: Empty 0-item trade must be refused before confirming
        assert!(mgr.confirm(a).is_err());
        let cancelled = mgr.cancel_for_player(a);
        assert!(cancelled.is_some());
        assert!(mgr.active_session(a).is_none());
        assert!(mgr.active_session(b).is_none());

        // P0-24: TTL expiration frees both players (anti-trade-lock DoS)
        let tid = mgr.request_trade(a, "Alice".into(), b, "Bob".into()).unwrap();
        let created = mgr.sessions.get(&tid).unwrap().created_at;
        assert!(mgr.gc_expired(created + TRADE_PENDING_TTL_SECS - 1).is_empty());
        let expired = mgr.gc_expired(created + TRADE_PENDING_TTL_SECS);
        assert_eq!(expired.len(), 1);
        assert!(mgr.active_session(a).is_none());
        assert!(mgr.active_session(b).is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn offered_count_accumulates_per_item_and_resets_on_cancel() {
        let mut mgr = TradeManager::default();
        let a = 10u128;
        let b = 20u128;
        assert_eq!(mgr.offered_count(a, "baf2:motor"), 0);
        mgr.request_trade(a, "Alice".into(), b, "Bob".into()).unwrap();
        mgr.accept_trade(b).unwrap();
        mgr.add_offer(a, "baf2:motor".into(), 3).unwrap();
        mgr.add_offer(a, "baf2:motor".into(), 4).unwrap();
        mgr.add_offer(b, "baf2:steel_bar".into(), 12).unwrap();
        assert_eq!(mgr.offered_count(a, "baf2:motor"), 7);
        assert_eq!(mgr.offered_count(a, "baf2:steel_bar"), 0);
        assert_eq!(mgr.offered_count(b, "baf2:steel_bar"), 12);
        mgr.cancel_for_player(a);
        assert_eq!(mgr.offered_count(a, "baf2:motor"), 0);
    }
}
