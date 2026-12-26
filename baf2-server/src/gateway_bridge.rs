//! Asynchronous Non-Blocking Signed `baf2-server -> factory-gateway` RPC Bridge (Lot 2).
//!
//! Watchdog Invariant:
//! - Main server tick NEVER performs blocking network I/O!
//! - All audit logs and persistent in-game sanctions (`warn`, `kick`, `mute`, `tempban <= 7j`)
//!   are pushed onto an unbounded `std::sync::mpsc` channel consumed by a dedicated worker thread
//!   (`baf2-gw-bridge`) using strict `2s` connect / `3s` I/O timeouts and `X-Internal-Secret`.
//! - Asynchronous result notifications return via a small bounded feedback queue drained cleanly
//!   on the server tick so Staff receive live chat/toast confirmation with 0ms tick stalls.

use horizon_baf2_proto::StaffVaultSummary;
use std::collections::VecDeque;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::time::Duration;

#[derive(Clone, Debug)]
pub struct GatewayBridgeFeedback {
    pub actor_uuid: u128,
    pub message: String,
}

#[derive(Clone, Debug)]
pub enum GatewayVaultEvent {
    SummaryUpdated {
        player_uuid: u128,
        summary: StaffVaultSummary,
        toast: Option<String>,
    },
    WorldBundleReady {
        player_uuid: u128,
        preset_id: String,
        bundle: serde_json::Value,
        restore_island: bool,
        restore_inventory: bool,
        manual: bool,
    },
    ErrorToast {
        player_uuid: u128,
        message: String,
    },
}

/// Minimal dependency-free RFC 4648 standard Base64 encoder for island voxel blobs.
pub fn encode_base64_std(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0];
        let b1 = if chunk.len() > 1 { chunk[1] } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] } else { 0 };
        out.push(TABLE[(b0 >> 2) as usize] as char);
        out.push(TABLE[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[(((b1 & 0x0f) << 2) | (b2 >> 6)) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(b2 & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

/// Minimal dependency-free RFC 4648 standard Base64 decoder for island voxel blobs.
pub fn decode_base64_std(input: &str) -> Result<Vec<u8>, String> {
    let clean: Vec<u8> = input
        .bytes()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();
    if !clean.len().is_multiple_of(4) {
        return Err("base64 length not multiple of 4".into());
    }
    let val = |b: u8| -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    };
    let mut out = Vec::with_capacity((clean.len() / 4) * 3);
    for (ci, chunk) in clean.as_chunks::<4>().0.iter().enumerate() {
        let is_last = (ci + 1) * 4 == clean.len();
        let c0 = val(chunk[0]).ok_or_else(|| "invalid base64 byte".to_owned())?;
        let c1 = val(chunk[1]).ok_or_else(|| "invalid base64 byte".to_owned())?;
        out.push((c0 << 2) | (c1 >> 4));
        if chunk[2] == b'=' {
            if !is_last || chunk[3] != b'=' {
                return Err("invalid base64 padding".into());
            }
            break;
        }
        let c2 = val(chunk[2]).ok_or_else(|| "invalid base64 byte".to_owned())?;
        out.push((c1 << 4) | (c2 >> 2));
        if chunk[3] == b'=' {
            if !is_last {
                return Err("invalid base64 padding".into());
            }
            break;
        }
        let c3 = val(chunk[3]).ok_or_else(|| "invalid base64 byte".to_owned())?;
        out.push((c2 << 6) | c3);
    }
    Ok(out)
}

#[derive(Clone, Debug)]
pub struct InGameAuditRelay {
    pub actor_uuid: String,
    pub actor_name: String,
    pub actor_role: String,
    pub category: String,
    pub severity: String,
    pub event_type: String,
    pub target_uuid: Option<String>,
    pub target_name: Option<String>,
    pub reason: String,
    pub details_json: serde_json::Value,
}

#[derive(Clone, Debug)]
pub struct InGameSanctionRelay {
    pub actor_uuid_num: u128,
    pub actor_uuid: String,
    pub actor_name: String,
    pub actor_role: String,
    pub target_uuid: Option<String>,
    pub target_name: String,
    pub kind: String,
    pub duration_secs: Option<u64>,
    pub reason: String,
}

enum BridgeJob {
    Audit(InGameAuditRelay),
    Sanction(InGameSanctionRelay),
    VaultStatusFetch {
        player_uuid: u128,
        uuid_dashed: String,
    },
    VaultSave {
        player_uuid: u128,
        payload: serde_json::Value,
    },
    VaultWorldFetch {
        player_uuid: u128,
        uuid_dashed: String,
        fallback_preset_id: String,
        restore_island: bool,
        restore_inventory: bool,
        manual: bool,
    },
    VaultDelete {
        player_uuid: u128,
        uuid_dashed: String,
    },
    BillingBadgeToggle {
        uuid_dashed: String,
        visible: bool,
    },
}

struct BridgeConfig {
    host_port: String,
    base_path: String,
    secret: String,
}

impl BridgeConfig {
    fn from_env() -> Option<Self> {
        let raw_url = std::env::var("GATEWAY_INTERNAL_URL").ok()?;
        let secret = std::env::var("INTERNAL_RPC_SECRET").ok()?;
        Self::parse(&raw_url, &secret)
    }

    fn parse(raw_url: &str, secret: &str) -> Option<Self> {
        let url = raw_url.trim();
        let secret = secret.trim();
        if url.is_empty() || secret.is_empty() {
            return None;
        }
        let rest = url
            .strip_prefix("http://")
            .or_else(|| url.strip_prefix("https://"))
            .unwrap_or(url);
        let (host_port, base_path) = match rest.split_once('/') {
            Some((hp, p)) => (hp.trim(), format!("/{}", p.trim_end_matches('/'))),
            None => (rest.trim(), String::new()),
        };
        if host_port.is_empty() {
            return None;
        }
        let host_port = if host_port.contains(':') {
            host_port.to_owned()
        } else {
            format!("{host_port}:80")
        };
        Some(Self {
            host_port,
            base_path: if base_path == "/" { String::new() } else { base_path },
            secret: secret.to_owned(),
        })
    }
}

pub struct GatewayBridge {
    tx: Option<mpsc::Sender<BridgeJob>>,
    feedback: Arc<Mutex<VecDeque<GatewayBridgeFeedback>>>,
    vault_events: Arc<Mutex<VecDeque<GatewayVaultEvent>>>,
}

static SHARED_GATEWAY_BRIDGE: OnceLock<GatewayBridge> = OnceLock::new();

pub fn shared_gateway_bridge() -> &'static GatewayBridge {
    SHARED_GATEWAY_BRIDGE.get_or_init(GatewayBridge::start_from_env)
}

impl GatewayBridge {
    pub fn start_from_env() -> Self {
        let feedback = Arc::new(Mutex::new(VecDeque::new()));
        let vault_events = Arc::new(Mutex::new(VecDeque::new()));
        let Some(cfg) = BridgeConfig::from_env() else {
            log::debug!("baf2_engine: GATEWAY_INTERNAL_URL unset; in-game gateway bridge disabled");
            return Self {
                tx: None,
                feedback,
                vault_events,
            };
        };
        Self::start_with_config(cfg, feedback, vault_events)
    }

    fn start_with_config(
        cfg: BridgeConfig,
        feedback: Arc<Mutex<VecDeque<GatewayBridgeFeedback>>>,
        vault_events: Arc<Mutex<VecDeque<GatewayVaultEvent>>>,
    ) -> Self {
        let (tx, rx) = mpsc::channel::<BridgeJob>();
        let fb_clone = feedback.clone();
        let ve_clone = vault_events.clone();
        let spawn_res = std::thread::Builder::new()
            .name("baf2-gw-bridge".into())
            .spawn(move || {
                log::info!(
                    "baf2_engine: async gateway bridge started -> {}",
                    cfg.host_port
                );
                let push_vault = |ev: GatewayVaultEvent| {
                    if let Ok(mut q) = ve_clone.lock() {
                        if q.len() >= 64 {
                            q.pop_front();
                        }
                        q.push_back(ev);
                    }
                };
                while let Ok(job) = rx.recv() {
                    match job {
                        BridgeJob::Audit(a) => {
                            let body = serde_json::json!({
                                "actor_uuid": a.actor_uuid,
                                "actor_name": a.actor_name,
                                "actor_role": a.actor_role,
                                "category": a.category,
                                "severity": a.severity,
                                "event_type": a.event_type,
                                "target_uuid": a.target_uuid,
                                "target_name": a.target_name,
                                "reason": a.reason,
                                "details": a.details_json,
                            });
                            if let Err(e) = request_json(&cfg, "POST", "/internal/staff/ingame-audit", Some(&body)) {
                                log::warn!("baf2-gw-bridge audit relay failed: {e}");
                            }
                        }
                        BridgeJob::Sanction(s) => {
                            let body = serde_json::json!({
                                "actor_uuid": s.actor_uuid,
                                "actor_name": s.actor_name,
                                "actor_role": s.actor_role,
                                "target_uuid": s.target_uuid,
                                "target_name": s.target_name,
                                "kind": s.kind,
                                "duration_secs": s.duration_secs,
                                "reason": s.reason,
                            });
                            let msg = match request_json(&cfg, "POST", "/internal/staff/ingame-sanction", Some(&body)) {
                                Ok((200..=299, resp_val)) => {
                                    let sref = resp_val
                                        .get("sanction")
                                        .and_then(|x| x.get("sanction_ref"))
                                        .and_then(|x| x.as_str())
                                        .unwrap_or("OK");
                                    format!(
                                        "[Sanction {sref}] {} ({}) enregistrée dans le Back-Office et l'audit v2.",
                                        s.target_name, s.kind
                                    )
                                }
                                Ok((status, resp_val)) => {
                                    let err = resp_val
                                        .get("error")
                                        .and_then(|x| x.as_str())
                                        .unwrap_or("erreur gateway");
                                    format!("[Sanction] Refusée par le Back-Office (HTTP {status}) : {err}")
                                }
                                Err(e) => {
                                    log::warn!("baf2-gw-bridge sanction relay failed: {e}");
                                    format!("[Sanction] Appliquée en jeu mais relais Back-Office indisponible ({e}).")
                                }
                            };
                            if let Ok(mut q) = fb_clone.lock() {
                                if q.len() >= 64 {
                                    q.pop_front();
                                }
                                q.push_back(GatewayBridgeFeedback {
                                    actor_uuid: s.actor_uuid_num,
                                    message: msg,
                                });
                            }
                        }
                        BridgeJob::VaultStatusFetch {
                            player_uuid,
                            uuid_dashed,
                        } => {
                            let path = format!("/internal/staff/admin-vault/status/{uuid_dashed}");
                            if let Ok((200..=299, resp_val)) = request_json(&cfg, "GET", &path, None)
                                && let Some(s_val) = resp_val.get("summary")
                                && let Ok(summary) = serde_json::from_value::<StaffVaultSummary>(s_val.clone())
                            {
                                push_vault(GatewayVaultEvent::SummaryUpdated {
                                    player_uuid,
                                    summary,
                                    toast: None,
                                });
                            }
                        }
                        BridgeJob::VaultSave {
                            player_uuid,
                            payload,
                        } => {
                            match request_json(&cfg, "POST", "/internal/staff/admin-vault/save", Some(&payload)) {
                                Ok((200..=299, resp_val)) => {
                                    if let Some(s_val) = resp_val.get("summary")
                                        && let Ok(summary) =
                                            serde_json::from_value::<StaffVaultSummary>(s_val.clone())
                                    {
                                        push_vault(GatewayVaultEvent::SummaryUpdated {
                                            player_uuid,
                                            summary,
                                            toast: Some(
                                                "Coffre Anti-Reset Admin sauvegardé (/data/admin-vault)."
                                                    .into(),
                                            ),
                                        });
                                    } else {
                                        push_vault(GatewayVaultEvent::ErrorToast {
                                            player_uuid,
                                            message: "Coffre Anti-Reset sauvegardé.".into(),
                                        });
                                    }
                                }
                                Ok((status, resp_val)) => {
                                    let err = resp_val
                                        .get("error")
                                        .and_then(|x| x.as_str())
                                        .unwrap_or("erreur gateway");
                                    push_vault(GatewayVaultEvent::ErrorToast {
                                        player_uuid,
                                        message: format!("Échec sauvegarde Coffre (HTTP {status}) : {err}"),
                                    });
                                }
                                Err(e) => {
                                    push_vault(GatewayVaultEvent::ErrorToast {
                                        player_uuid,
                                        message: format!("Passerelle Coffre indisponible ({e})."),
                                    });
                                }
                            }
                        }
                        BridgeJob::VaultWorldFetch {
                            player_uuid,
                            uuid_dashed,
                            fallback_preset_id,
                            restore_island,
                            restore_inventory,
                            manual,
                        } => {
                            let path = format!("/internal/staff/admin-vault/world-bundle/{uuid_dashed}");
                            match request_json(&cfg, "GET", &path, None) {
                                Ok((200..=299, resp_val)) => {
                                    let preset_id = resp_val
                                        .get("preset_id")
                                        .and_then(|v| v.as_str())
                                        .filter(|s| !s.is_empty())
                                        .unwrap_or(&fallback_preset_id)
                                        .to_owned();
                                    if let Some(bundle) = resp_val.get("bundle")
                                        && !bundle.is_null()
                                    {
                                        push_vault(GatewayVaultEvent::WorldBundleReady {
                                            player_uuid,
                                            preset_id,
                                            bundle: bundle.clone(),
                                            restore_island,
                                            restore_inventory,
                                            manual,
                                        });
                                    } else if manual {
                                        push_vault(GatewayVaultEvent::ErrorToast {
                                            player_uuid,
                                            message: "Aucune île ni inventaire sauvegardé dans votre Coffre."
                                                .into(),
                                        });
                                    }
                                }
                                Ok((status, resp_val)) => {
                                    if manual {
                                        let err = resp_val
                                            .get("error")
                                            .and_then(|x| x.as_str())
                                            .unwrap_or("introuvable");
                                        push_vault(GatewayVaultEvent::ErrorToast {
                                            player_uuid,
                                            message: format!(
                                                "Restauration Coffre impossible (HTTP {status}) : {err}"
                                            ),
                                        });
                                    }
                                }
                                Err(e) => {
                                    if manual {
                                        push_vault(GatewayVaultEvent::ErrorToast {
                                            player_uuid,
                                            message: format!("Passerelle Coffre indisponible ({e})."),
                                        });
                                    }
                                }
                            }
                        }
                        BridgeJob::VaultDelete {
                            player_uuid,
                            uuid_dashed,
                        } => {
                            let path = format!("/internal/staff/admin-vault/{uuid_dashed}");
                            match request_json(&cfg, "DELETE", &path, None) {
                                Ok((200..=299, resp_val)) => {
                                    if let Some(s_val) = resp_val.get("summary")
                                        && let Ok(summary) =
                                            serde_json::from_value::<StaffVaultSummary>(s_val.clone())
                                    {
                                        push_vault(GatewayVaultEvent::SummaryUpdated {
                                            player_uuid,
                                            summary,
                                            toast: Some(
                                                "Sauvegarde Coffre Anti-Reset supprimée.".into(),
                                            ),
                                        });
                                    }
                                }
                                Ok((status, resp_val)) => {
                                    let err = resp_val
                                        .get("error")
                                        .and_then(|x| x.as_str())
                                        .unwrap_or("erreur");
                                    push_vault(GatewayVaultEvent::ErrorToast {
                                        player_uuid,
                                        message: format!("Suppression Coffre refusée (HTTP {status}) : {err}"),
                                    });
                                }
                                Err(e) => {
                                    push_vault(GatewayVaultEvent::ErrorToast {
                                        player_uuid,
                                        message: format!("Passerelle Coffre indisponible ({e})."),
                                    });
                                }
                            }
                        }
                        BridgeJob::BillingBadgeToggle {
                            uuid_dashed,
                            visible,
                        } => {
                            let body = serde_json::json!({
                                "player_uuid": uuid_dashed,
                                "visible": visible,
                            });
                            if let Err(e) = request_json(
                                &cfg,
                                "POST",
                                "/internal/billing/player-badge",
                                Some(&body),
                            ) {
                                log::warn!("baf2-gw-bridge billing badge sync failed: {e}");
                            }
                        }
                    }
                }
            });
        match spawn_res {
            Ok(_) => Self {
                tx: Some(tx),
                feedback,
                vault_events,
            },
            Err(e) => {
                log::warn!("baf2_engine: failed to spawn gateway bridge thread: {e}");
                Self {
                    tx: None,
                    feedback,
                    vault_events,
                }
            }
        }
    }

    #[cfg(test)]
    pub fn is_configured(&self) -> bool {
        self.tx.is_some()
    }

    pub fn enqueue_audit(&self, relay: InGameAuditRelay) {
        if let Some(ref tx) = self.tx {
            let _ = tx.send(BridgeJob::Audit(relay));
        }
    }

    pub fn enqueue_sanction(&self, relay: InGameSanctionRelay) -> bool {
        if let Some(ref tx) = self.tx {
            tx.send(BridgeJob::Sanction(relay)).is_ok()
        } else {
            false
        }
    }

    pub fn enqueue_billing_badge_toggle(&self, player_uuid: u128, visible: bool) -> bool {
        if let Some(ref tx) = self.tx {
            let uuid_dashed = crate::format_uuid_dashed(player_uuid);
            tx.send(BridgeJob::BillingBadgeToggle {
                uuid_dashed,
                visible,
            })
            .is_ok()
        } else {
            false
        }
    }

    pub fn enqueue_vault_status_fetch(&self, player_uuid: u128) -> bool {
        if let Some(ref tx) = self.tx {
            tx.send(BridgeJob::VaultStatusFetch {
                player_uuid,
                uuid_dashed: crate::format_uuid_dashed(player_uuid),
            })
            .is_ok()
        } else {
            false
        }
    }

    pub fn enqueue_vault_save(&self, player_uuid: u128, payload: serde_json::Value) -> bool {
        if let Some(ref tx) = self.tx {
            tx.send(BridgeJob::VaultSave {
                player_uuid,
                payload,
            })
            .is_ok()
        } else {
            false
        }
    }

    pub fn enqueue_vault_world_fetch(
        &self,
        player_uuid: u128,
        fallback_preset_id: String,
        restore_island: bool,
        restore_inventory: bool,
        manual: bool,
    ) -> bool {
        if let Some(ref tx) = self.tx {
            tx.send(BridgeJob::VaultWorldFetch {
                player_uuid,
                uuid_dashed: crate::format_uuid_dashed(player_uuid),
                fallback_preset_id,
                restore_island,
                restore_inventory,
                manual,
            })
            .is_ok()
        } else {
            false
        }
    }

    pub fn enqueue_vault_delete(&self, player_uuid: u128) -> bool {
        if let Some(ref tx) = self.tx {
            tx.send(BridgeJob::VaultDelete {
                player_uuid,
                uuid_dashed: crate::format_uuid_dashed(player_uuid),
            })
            .is_ok()
        } else {
            false
        }
    }

    pub fn drain_feedback(&self) -> Vec<GatewayBridgeFeedback> {
        self.feedback
            .lock()
            .map(|mut q| q.drain(..).collect())
            .unwrap_or_default()
    }

    pub fn drain_vault_events(&self) -> Vec<GatewayVaultEvent> {
        self.vault_events
            .lock()
            .map(|mut q| q.drain(..).collect())
            .unwrap_or_default()
    }
}

fn request_json(
    cfg: &BridgeConfig,
    method: &str,
    path: &str,
    payload: Option<&serde_json::Value>,
) -> Result<(u16, serde_json::Value), String> {
    let body_bytes = match payload {
        Some(p) => serde_json::to_vec(p).map_err(|e| format!("serialize: {e}"))?,
        None => Vec::new(),
    };
    let addr = cfg
        .host_port
        .to_socket_addrs()
        .map_err(|e| format!("resolve {}: {e}", cfg.host_port))?
        .next()
        .ok_or_else(|| format!("no address for {}", cfg.host_port))?;
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(2))
        .map_err(|e| format!("connect {}: {e}", cfg.host_port))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(6)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(6)));

    let full_path = format!("{}{}", cfg.base_path, path);
    let req = if payload.is_some() {
        format!(
            "{method} {full_path} HTTP/1.1\r\n\
             Host: {}\r\n\
             Content-Type: application/json\r\n\
             Content-Length: {}\r\n\
             X-Internal-Secret: {}\r\n\
             Connection: close\r\n\r\n",
            cfg.host_port,
            body_bytes.len(),
            cfg.secret
        )
    } else {
        format!(
            "{method} {full_path} HTTP/1.1\r\n\
             Host: {}\r\n\
             X-Internal-Secret: {}\r\n\
             Connection: close\r\n\r\n",
            cfg.host_port, cfg.secret
        )
    };
    stream
        .write_all(req.as_bytes())
        .and_then(|_| {
            if !body_bytes.is_empty() {
                stream.write_all(&body_bytes)
            } else {
                Ok(())
            }
        })
        .and_then(|_| stream.flush())
        .map_err(|e| format!("write: {e}"))?;

    let mut raw_resp = Vec::with_capacity(4096);
    let _ = stream.read_to_end(&mut raw_resp);
    let text = String::from_utf8_lossy(&raw_resp);
    let status = text
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(502);
    let json_body = text
        .split_once("\r\n\r\n")
        .map(|(_, b)| b)
        .and_then(|b| serde_json::from_str::<serde_json::Value>(b.trim()).ok())
        .unwrap_or_else(|| serde_json::json!({}));
    Ok((status, json_body))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn async_gateway_bridge_delivers_signed_sanction_and_queues_feedback() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let srv = std::thread::spawn(move || {
            let (mut conn, _) = listener.accept().unwrap();
            // The bridge sends the head, then the body: one read may bring the head alone.
            let whole = |req: &str| {
                req.split_once("\r\n\r\n").is_some_and(|(head, body)| {
                    head.lines()
                        .find_map(|l| l.strip_prefix("Content-Length: "))
                        .and_then(|len| len.trim().parse::<usize>().ok())
                        .is_some_and(|len| body.len() >= len)
                })
            };
            let mut buf = [0u8; 4096];
            let mut req = String::new();
            while !whole(&req) {
                let n = conn.read(&mut buf).unwrap();
                assert!(n > 0, "the request ended before its body: {req}");
                req.push_str(&String::from_utf8_lossy(&buf[..n]));
            }
            assert!(req.starts_with("POST /internal/staff/ingame-sanction HTTP/1.1"));
            assert!(req.contains("X-Internal-Secret: test-bridge-secret-123456"));
            assert!(req.contains("\"kind\":\"mute\""));
            let body = r#"{"ok":true,"sanction":{"sanction_ref":"MF-SAN-TEST0001"}}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            conn.write_all(resp.as_bytes()).unwrap();
        });

        let cfg = BridgeConfig::parse(&format!("http://{addr}"), "test-bridge-secret-123456")
            .expect("valid bridge config");
        let bridge = GatewayBridge::start_with_config(
            cfg,
            Arc::new(Mutex::new(VecDeque::new())),
            Arc::new(Mutex::new(VecDeque::new())),
        );
        assert!(bridge.is_configured());
        assert!(bridge.enqueue_sanction(InGameSanctionRelay {
            actor_uuid_num: 42,
            actor_uuid: "00000000-0000-4000-8000-000000000042".into(),
            actor_name: "AdminTest".into(),
            actor_role: "admin".into(),
            target_uuid: Some("00000000-0000-4000-8000-000000000099".into()),
            target_name: "Griefer".into(),
            kind: "mute".into(),
            duration_secs: Some(3600),
            reason: "Spam chat".into(),
        }));

        srv.join().unwrap();
        let mut fb = Vec::new();
        for _ in 0..40 {
            fb = bridge.drain_feedback();
            if !fb.is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        assert_eq!(fb.len(), 1);
        assert_eq!(fb[0].actor_uuid, 42);
        assert!(fb[0].message.contains("MF-SAN-TEST0001"));
    }
}
