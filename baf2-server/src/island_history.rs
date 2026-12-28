//! Dedicated per-island rolling snapshot history (`island_history.sqlite`, `ADR-0018` DA-13).
//!
//! Architecture & Storage Discipline:
//! - Isolated SQLite WAL file `<world_dir>/island_history.sqlite` so rollback snapshots never bloat
//!   the live `baf2-world.sqlite` transaction log.
//! - Content-addressed SHA-256 deduplication in `snapshot_blobs` (identical islands share 1 blob).
//! - 5 rolling retention buckets (`1h`, `6h`, `24h`, `3d`, `7d`) plus up to 10 explicit pins
//!   (`pin_pre_edit`, `pin_pre_rollback`, `pin_manual`) per island.

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::time::Duration;

const BUCKET_AGES_SECS: &[(&str, i64)] = &[
    ("1h", 0),
    ("6h", 6 * 3600),
    ("24h", 24 * 3600),
    ("3d", 3 * 86_400),
    ("7d", 7 * 86_400),
];
const MAX_PINS_PER_ISLAND: i64 = 10;
const ASYNC_QUEUE_CAPACITY: usize = 64;

enum HistoryJob {
    Rolling {
        island_id: String,
        voxel_blob: Vec<u8>,
        state_json: String,
        block_count: u32,
        now: i64,
    },
    Flush(mpsc::Sender<()>),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct IslandSnapshotInfo {
    pub id: i64,
    pub island_id: String,
    pub bucket: String,
    pub sha256: String,
    pub block_count: u32,
    pub note: Option<String>,
    pub created_at: i64,
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
pub struct LoadedIslandSnapshot {
    pub id: i64,
    pub island_id: String,
    pub bucket: String,
    pub sha256: String,
    pub voxel_blob: Vec<u8>,
    pub state_json: String,
    pub block_count: u32,
    pub created_at: i64,
}

#[derive(Clone)]
pub struct IslandHistoryDb {
    conn: Arc<Mutex<Connection>>,
    path: PathBuf,
    worker_tx: Arc<OnceLock<mpsc::SyncSender<HistoryJob>>>,
}

impl IslandHistoryDb {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, String> {
        let p = path.as_ref().to_path_buf();
        if let Some(parent) = p.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|e| format!("create history dir: {e}"))?;
        }
        let conn = Connection::open(&p).map_err(|e| format!("open island_history.sqlite: {e}"))?;
        conn.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            PRAGMA synchronous = NORMAL;
            PRAGMA foreign_keys = ON;
            PRAGMA busy_timeout = 5000;

            CREATE TABLE IF NOT EXISTS snapshot_blobs (
                sha256 TEXT PRIMARY KEY,
                voxel_blob BLOB NOT NULL,
                state_json TEXT NOT NULL,
                block_count INTEGER NOT NULL DEFAULT 0,
                created_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS island_snapshot_points (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                island_id TEXT NOT NULL,
                bucket TEXT NOT NULL,
                sha256 TEXT NOT NULL REFERENCES snapshot_blobs(sha256) ON DELETE CASCADE,
                note TEXT,
                created_at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_island_snap_points_island
                ON island_snapshot_points(island_id, created_at DESC);
            CREATE INDEX IF NOT EXISTS idx_island_snap_points_sha
                ON island_snapshot_points(sha256);
            ",
        )
        .map_err(|e| format!("init island_history schema: {e}"))?;

        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
            path: p,
            worker_tx: Arc::new(OnceLock::new()),
        })
    }

    fn worker_sender(&self) -> &mpsc::SyncSender<HistoryJob> {
        self.worker_tx.get_or_init(|| {
            let (tx, rx) = mpsc::sync_channel::<HistoryJob>(ASYNC_QUEUE_CAPACITY);
            let db = self.clone();
            let _ = std::thread::Builder::new()
                .name("hf-island-history".to_owned())
                .spawn(move || {
                    while let Ok(job) = rx.recv() {
                        match job {
                            HistoryJob::Rolling {
                                island_id,
                                voxel_blob,
                                state_json,
                                block_count,
                                now,
                            } => {
                                if let Err(err) = db.record_rolling_snapshot(
                                    &island_id,
                                    &voxel_blob,
                                    &state_json,
                                    block_count,
                                    now,
                                ) {
                                    log::warn!(
                                        "baf2 island_history: async rolling snapshot failed for {island_id}: {err}"
                                    );
                                }
                            }
                            HistoryJob::Flush(ack) => {
                                let _ = ack.send(());
                            }
                        }
                    }
                });
            tx
        })
    }

    /// Non-blocking enqueue for 20 Hz tick-path rolling snapshots: offloads SHA-256 hashing,
    /// SQLite WAL transaction, and orphan blob GC to the dedicated `hf-island-history` worker thread.
    /// Never stalls the server tick loop (drops gracefully if the bounded queue is saturated).
    pub fn enqueue_rolling_snapshot(
        &self,
        island_id: impl Into<String>,
        voxel_blob: Vec<u8>,
        state_json: String,
        block_count: u32,
        now: i64,
    ) -> bool {
        let job = HistoryJob::Rolling {
            island_id: island_id.into(),
            voxel_blob,
            state_json,
            block_count,
            now,
        };
        match self.worker_sender().try_send(job) {
            Ok(()) => true,
            Err(mpsc::TrySendError::Full(_)) => {
                log::warn!("baf2 island_history: async queue full ({ASYNC_QUEUE_CAPACITY}) — skipping non-critical rolling checkpoint");
                false
            }
            Err(mpsc::TrySendError::Disconnected(_)) => false,
        }
    }

    /// Waits (bounded to 5 s) for all already-enqueued rolling snapshots to commit on graceful shutdown.
    pub fn flush_pending(&self) {
        let Some(tx) = self.worker_tx.get() else {
            return;
        };
        let (ack_tx, ack_rx) = mpsc::channel();
        if tx.send(HistoryJob::Flush(ack_tx)).is_ok() {
            let _ = ack_rx.recv_timeout(Duration::from_secs(5));
        }
    }

    #[allow(dead_code)]
    pub fn path(&self) -> &Path {
        &self.path
    }

    fn upsert_blob_tx(
        tx: &rusqlite::Transaction<'_>,
        voxel_blob: &[u8],
        state_json: &str,
        block_count: u32,
        now: i64,
    ) -> Result<String, String> {
        let sha = sha256_hex_pair(voxel_blob, state_json.as_bytes());
        tx.execute(
            "INSERT OR IGNORE INTO snapshot_blobs (sha256, voxel_blob, state_json, block_count, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![&sha, voxel_blob, state_json, block_count as i64, now],
        )
        .map_err(|e| format!("insert snapshot_blob: {e}"))?;
        Ok(sha)
    }

    fn gc_orphan_blobs_tx(tx: &rusqlite::Transaction<'_>) {
        let _ = tx.execute(
            "DELETE FROM snapshot_blobs
             WHERE sha256 NOT IN (SELECT DISTINCT sha256 FROM island_snapshot_points)",
            [],
        );
    }

    /// Records a rolling snapshot for `island_id`, promoting older snapshots across the 5 buckets
    /// (`1h`, `6h`, `24h`, `3d`, `7d`) and pruning superseded points + orphan blobs.
    pub fn record_rolling_snapshot(
        &self,
        island_id: &str,
        voxel_blob: &[u8],
        state_json: &str,
        block_count: u32,
        now: i64,
    ) -> Result<i64, String> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn
            .transaction()
            .map_err(|e| format!("begin rolling snapshot tx: {e}"))?;
        let sha = Self::upsert_blob_tx(&tx, voxel_blob, state_json, block_count, now)?;

        // Promote existing rolling points into coarser buckets when they cross age thresholds
        for window in BUCKET_AGES_SECS.windows(2).rev() {
            let (src_bucket, _) = window[0];
            let (dst_bucket, min_age) = window[1];
            let src_row: Option<(i64, String, i64)> = tx
                .query_row(
                    "SELECT id, sha256, created_at FROM island_snapshot_points
                     WHERE island_id = ?1 AND bucket = ?2
                     ORDER BY created_at DESC LIMIT 1",
                    params![island_id, src_bucket],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()
                .map_err(|e| format!("query bucket {src_bucket}: {e}"))?;
            if let Some((_src_id, src_sha, src_ts)) = src_row
                && now.saturating_sub(src_ts) >= min_age
            {
                let dst_recent: Option<i64> = tx
                    .query_row(
                        "SELECT created_at FROM island_snapshot_points
                         WHERE island_id = ?1 AND bucket = ?2
                         ORDER BY created_at DESC LIMIT 1",
                        params![island_id, dst_bucket],
                        |r| r.get(0),
                    )
                    .optional()
                    .map_err(|e| format!("query dst {dst_bucket}: {e}"))?;
                let should_promote =
                    dst_recent.is_none_or(|ts| now.saturating_sub(ts) >= min_age);
                if should_promote {
                    let _ = tx.execute(
                        "DELETE FROM island_snapshot_points WHERE island_id = ?1 AND bucket = ?2",
                        params![island_id, dst_bucket],
                    );
                    let _ = tx.execute(
                        "INSERT INTO island_snapshot_points (island_id, bucket, sha256, note, created_at)
                         VALUES (?1, ?2, ?3, 'auto-rollover', ?4)",
                        params![island_id, dst_bucket, src_sha, src_ts],
                    );
                }
            }
        }

        // Replace `1h` rolling point with the freshest state
        let _ = tx.execute(
            "DELETE FROM island_snapshot_points WHERE island_id = ?1 AND bucket = '1h'",
            params![island_id],
        );
        tx.execute(
            "INSERT INTO island_snapshot_points (island_id, bucket, sha256, note, created_at)
             VALUES (?1, '1h', ?2, 'auto-checkpoint', ?3)",
            params![island_id, &sha, now],
        )
        .map_err(|e| format!("insert 1h snapshot point: {e}"))?;
        let id = tx.last_insert_rowid();

        Self::gc_orphan_blobs_tx(&tx);
        tx.commit().map_err(|e| format!("commit rolling snapshot: {e}"))?;
        Ok(id)
    }

    /// Records an explicit pinned snapshot (`pin_pre_edit`, `pin_pre_rollback`, `pin_manual`)
    /// never overwritten by rolling buckets (retains latest `MAX_PINS_PER_ISLAND` pins).
    pub fn record_pinned_snapshot(
        &self,
        island_id: &str,
        pin_kind: &str,
        note: &str,
        voxel_blob: &[u8],
        state_json: &str,
        block_count: u32,
        now: i64,
    ) -> Result<i64, String> {
        let bucket = match pin_kind.trim() {
            "pin_pre_edit" => "pin_pre_edit",
            "pin_pre_rollback" => "pin_pre_rollback",
            "pin_pre_delete" => "pin_pre_delete",
            "pin_pre_reset" => "pin_pre_reset",
            _ => "pin_manual",
        };
        let mut conn = self.conn.lock().unwrap();
        let tx = conn
            .transaction()
            .map_err(|e| format!("begin pin snapshot tx: {e}"))?;
        let sha = Self::upsert_blob_tx(&tx, voxel_blob, state_json, block_count, now)?;
        tx.execute(
            "INSERT INTO island_snapshot_points (island_id, bucket, sha256, note, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![island_id, bucket, &sha, note.trim(), now],
        )
        .map_err(|e| format!("insert pin snapshot point: {e}"))?;
        let id = tx.last_insert_rowid();

        let _ = tx.execute(
            "DELETE FROM island_snapshot_points
             WHERE island_id = ?1
               AND bucket LIKE 'pin_%'
               AND id NOT IN (
                 SELECT id FROM island_snapshot_points
                 WHERE island_id = ?1 AND bucket LIKE 'pin_%'
                 ORDER BY id DESC
                 LIMIT ?2
               )",
            params![island_id, MAX_PINS_PER_ISLAND],
        );
        Self::gc_orphan_blobs_tx(&tx);
        tx.commit().map_err(|e| format!("commit pin snapshot: {e}"))?;
        Ok(id)
    }

    pub fn list_snapshots(&self, island_id: &str, limit: usize) -> Result<Vec<IslandSnapshotInfo>, String> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn
            .prepare(
                "SELECT p.id, p.island_id, p.bucket, p.sha256, b.block_count, p.note, p.created_at
                 FROM island_snapshot_points p
                 JOIN snapshot_blobs b ON b.sha256 = p.sha256
                 WHERE p.island_id = ?1
                 ORDER BY p.created_at DESC, p.id DESC
                 LIMIT ?2",
            )
            .map_err(|e| format!("prepare list_snapshots: {e}"))?;
        let rows = stmt
            .query_map(params![island_id, limit.clamp(1, 64) as i64], |r| {
                Ok(IslandSnapshotInfo {
                    id: r.get(0)?,
                    island_id: r.get(1)?,
                    bucket: r.get(2)?,
                    sha256: r.get(3)?,
                    block_count: r.get::<_, i64>(4)?.max(0) as u32,
                    note: r.get(5)?,
                    created_at: r.get(6)?,
                })
            })
            .map_err(|e| format!("query list_snapshots: {e}"))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("collect list_snapshots: {e}"))?;
        Ok(rows)
    }

    pub fn load_snapshot(&self, snapshot_id: i64) -> Result<Option<LoadedIslandSnapshot>, String> {
        let conn = self.conn.lock().unwrap();
        let row = conn
            .query_row(
                "SELECT p.id, p.island_id, p.bucket, p.sha256, b.voxel_blob, b.state_json, b.block_count, p.created_at
                 FROM island_snapshot_points p
                 JOIN snapshot_blobs b ON b.sha256 = p.sha256
                 WHERE p.id = ?1",
                params![snapshot_id],
                |r| {
                    Ok(LoadedIslandSnapshot {
                        id: r.get(0)?,
                        island_id: r.get(1)?,
                        bucket: r.get(2)?,
                        sha256: r.get(3)?,
                        voxel_blob: r.get(4)?,
                        state_json: r.get(5)?,
                        block_count: r.get::<_, i64>(6)?.max(0) as u32,
                        created_at: r.get(7)?,
                    })
                },
            )
            .optional()
            .map_err(|e| format!("load_snapshot: {e}"))?;
        Ok(row)
    }

    pub fn unique_blob_count(&self) -> u64 {
        let conn = self.conn.lock().unwrap();
        conn.query_row("SELECT COUNT(*) FROM snapshot_blobs", [], |r| r.get::<_, i64>(0))
            .unwrap_or(0)
            .max(0) as u64
    }

    /// Purges all historical snapshot points and now-unreferenced blobs for deleted islands
    /// (called on GDPR Art. 17 player erasure so deleted solo islands never linger in history).
    pub fn delete_islands_history(&self, island_ids: &[String]) -> Result<usize, String> {
        if island_ids.is_empty() {
            return Ok(0);
        }
        let mut conn = self.conn.lock().map_err(|_| "history db mutex poisoned".to_owned())?;
        let tx = conn
            .transaction()
            .map_err(|e| format!("begin delete_islands_history: {e}"))?;
        let mut removed = 0usize;
        for isl_id in island_ids {
            removed += tx
                .execute(
                    "DELETE FROM island_snapshot_points WHERE island_id = ?1",
                    params![isl_id],
                )
                .map_err(|e| format!("delete island_snapshot_points: {e}"))?;
        }
        tx.execute(
            "DELETE FROM snapshot_blobs
             WHERE sha256 NOT IN (SELECT DISTINCT sha256 FROM island_snapshot_points)",
            [],
        )
        .map_err(|e| format!("gc orphan snapshot_blobs: {e}"))?;
        tx.commit()
            .map_err(|e| format!("commit delete_islands_history: {e}"))?;
        Ok(removed)
    }
}

/// Self-contained FIPS 180-4 SHA-256 (zero extra Cargo dependency) for content-addressed blob deduplication.
fn sha256_hex_pair(a: &[u8], b: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
        0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
        0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
        0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];
    let mut data = Vec::with_capacity(a.len() + b.len() + 1 + 64);
    data.extend_from_slice(a);
    data.push(0xff);
    data.extend_from_slice(b);
    let bit_len = (data.len() as u64).wrapping_mul(8);
    data.push(0x80);
    while (data.len() % 64) != 56 {
        data.push(0);
    }
    data.extend_from_slice(&bit_len.to_be_bytes());

    for off in (0..data.len()).step_by(64) {
        let block = &data[off..off + 64];
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                block[i * 4],
                block[i * 4 + 1],
                block[i * 4 + 2],
                block[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a0, mut b0, mut c0, mut d0, mut e0, mut f0, mut g0, mut h0] = h;
        for i in 0..64 {
            let s1 = e0.rotate_right(6) ^ e0.rotate_right(11) ^ e0.rotate_right(25);
            let ch = (e0 & f0) ^ ((!e0) & g0);
            let t1 = h0
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a0.rotate_right(2) ^ a0.rotate_right(13) ^ a0.rotate_right(22);
            let maj = (a0 & b0) ^ (a0 & c0) ^ (b0 & c0);
            let t2 = s0.wrapping_add(maj);
            h0 = g0;
            g0 = f0;
            f0 = e0;
            e0 = d0.wrapping_add(t1);
            d0 = c0;
            c0 = b0;
            b0 = a0;
            a0 = t1.wrapping_add(t2);
        }
        h[0] = h[0].wrapping_add(a0);
        h[1] = h[1].wrapping_add(b0);
        h[2] = h[2].wrapping_add(c0);
        h[3] = h[3].wrapping_add(d0);
        h[4] = h[4].wrapping_add(e0);
        h[5] = h[5].wrapping_add(f0);
        h[6] = h[6].wrapping_add(g0);
        h[7] = h[7].wrapping_add(h0);
    }
    let mut out = String::with_capacity(64);
    for word in h {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{word:08x}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rolling_buckets_deduplicate_blobs_and_preserve_pins() {
        let dir = std::env::temp_dir().join(format!("baf2-hist-test-{}", crate::world_db::unix_now()));
        let _ = std::fs::remove_dir_all(&dir);
        let hist = IslandHistoryDb::open(dir.join("island_history.sqlite")).unwrap();

        let t0 = 1_700_000_000i64;
        // Identical snapshots deduplicate into a single content-addressed blob
        let id1 = hist
            .record_rolling_snapshot("isl_alpha", b"voxel-v1", r#"{"tier":1}"#, 42, t0)
            .unwrap();
        let pin1 = hist
            .record_pinned_snapshot(
                "isl_alpha",
                "pin_pre_edit",
                "Avant edit-override",
                b"voxel-v1",
                r#"{"tier":1}"#,
                42,
                t0 + 60,
            )
            .unwrap();
        assert_eq!(hist.unique_blob_count(), 1);
        assert_ne!(id1, pin1);

        // 7 hours later, a new state rolls `1h` -> `6h` and keeps the pin untouched
        let id2 = hist
            .record_rolling_snapshot(
                "isl_alpha",
                b"voxel-v2",
                r#"{"tier":2}"#,
                80,
                t0 + 7 * 3600,
            )
            .unwrap();
        let list = hist.list_snapshots("isl_alpha", 20).unwrap();
        assert!(list.iter().any(|s| s.bucket == "1h" && s.id == id2));
        assert!(list.iter().any(|s| s.bucket == "6h"));
        assert!(list.iter().any(|s| s.bucket == "pin_pre_edit" && s.id == pin1));
        assert_eq!(hist.unique_blob_count(), 2);

        let loaded = hist.load_snapshot(pin1).unwrap().unwrap();
        assert_eq!(loaded.voxel_blob, b"voxel-v1");
        assert_eq!(loaded.block_count, 42);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn async_worker_commits_and_flushes_cleanly() {
        let dir = std::env::temp_dir().join(format!(
            "baf2-hist-async-test-{}",
            crate::world_db::unix_now()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let hist = IslandHistoryDb::open(dir.join("island_history.sqlite")).unwrap();

        let t0 = 1_700_100_000i64;
        assert!(hist.enqueue_rolling_snapshot(
            "isl_async",
            b"voxel-async-v1".to_vec(),
            r#"{"tier":3}"#.to_owned(),
            99,
            t0,
        ));
        assert!(hist.enqueue_rolling_snapshot(
            "isl_async",
            b"voxel-async-v2".to_vec(),
            r#"{"tier":4}"#.to_owned(),
            140,
            t0 + 7 * 3600,
        ));
        hist.flush_pending();

        let list = hist.list_snapshots("isl_async", 10).unwrap();
        assert!(list.iter().any(|s| s.bucket == "1h" && s.block_count == 140));
        assert!(list.iter().any(|s| s.bucket == "6h" && s.block_count == 99));
        assert_eq!(hist.unique_blob_count(), 2);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
