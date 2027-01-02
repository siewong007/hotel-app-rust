//! Client `request_id` idempotency for mutating RPCs.
//!
//! The contract requires every mutating RPC to honor a client-supplied
//! `request_id`: retrying the same `(user_id, method, request_id)` with an
//! identical payload replays the original response instead of executing the
//! mutation twice. Calling with the same key and different request parameters
//! fails with `INVALID_ARGUMENT`. REST has no equivalent — its mutations are
//! at-most-once per HTTP request — so this is strictly additive and changes no
//! existing behavior.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use prost::Message;
use sha2::{Digest, Sha256};
use sqlx::Row;
use tokio::sync::watch;
use tonic::{Response, Status};

use crate::core::db::DbPool;

const TTL: Duration = Duration::from_secs(60 * 60);
const TTL_SECS: i64 = 3600;
const MAX_ENTRIES: usize = 10_000;
const MAX_ENTRIES_PER_USER: usize = 512;
const MAX_REQUEST_ID_BYTES: usize = 128;
const INFLIGHT_WAIT_TIMEOUT: Duration = Duration::from_secs(30);

type CacheKey = (i64, String, [u8; 32]);
type Fingerprint = [u8; 32];

struct CacheEntry {
    bytes: Vec<u8>,
    fingerprint: Fingerprint,
    created_at: Instant,
}

#[derive(Default)]
struct CacheState {
    entries: HashMap<CacheKey, CacheEntry>,
    inflight: HashMap<CacheKey, watch::Receiver<bool>>,
}

struct InFlightGuard<'a> {
    state: &'a Mutex<CacheState>,
    key: Option<CacheKey>,
    done_tx: watch::Sender<bool>,
}

impl<'a> InFlightGuard<'a> {
    fn complete(mut self, bytes: Vec<u8>, fingerprint: Fingerprint) {
        if let Some(key) = self.key.take()
            && let Ok(mut state) = self.state.lock()
        {
            state.inflight.remove(&key);
            IdempotencyCache::insert_entry(&mut state.entries, key, bytes, fingerprint);
        }
        let _ = self.done_tx.send(true);
    }
}

impl Drop for InFlightGuard<'_> {
    fn drop(&mut self) {
        if let Some(key) = self.key.take() {
            if let Ok(mut state) = self.state.lock() {
                state.inflight.remove(&key);
            }
            let _ = self.done_tx.send(true);
        }
    }
}

#[derive(Default)]
pub struct IdempotencyCache {
    state: Mutex<CacheState>,
    pool: Option<DbPool>,
}

enum PgIdempotencyLookup {
    Hit(Vec<u8>),
    Conflict,
    Miss,
}

impl IdempotencyCache {
    /// Creates an idempotency cache backed by PostgreSQL `grpc_idempotency_keys`
    /// for multi-replica deduplication, while keeping a bounded local fast-path.
    pub fn with_pool(pool: DbPool) -> Self {
        Self {
            state: Mutex::new(CacheState::default()),
            pool: Some(pool),
        }
    }

    /// Canonical composite key scoped by `(user_id, method, request_id)` that
    /// fits within `grpc_idempotency_keys.idempotency_key` (`varchar(255)`).
    pub fn db_key(user_id: i64, method: &str, request_id: &str) -> String {
        let method_hash = hex::encode(&Sha256::digest(method.as_bytes())[..16]);
        let req_hash = hex::encode(Sha256::digest(request_id.as_bytes()));
        format!("{user_id}:{method_hash}:{req_hash}")
    }

    async fn lookup_pg(
        pool: &DbPool,
        db_key: &str,
        fingerprint_hex: &str,
    ) -> Result<PgIdempotencyLookup, Status> {
        let row = sqlx::query(
            "SELECT request_fingerprint, response_bytes, (expires_at > CURRENT_TIMESTAMP) AS is_valid \
             FROM grpc_idempotency_keys \
             WHERE idempotency_key = $1",
        )
        .bind(db_key)
        .fetch_optional(pool)
        .await
        .map_err(|e| {
            log::error!("gRPC idempotency lookup failed: {e}");
            Status::internal("An internal error occurred")
        })?;

        let Some(row) = row else {
            return Ok(PgIdempotencyLookup::Miss);
        };
        let is_valid: bool = row.try_get("is_valid").unwrap_or(false);
        if !is_valid {
            return Ok(PgIdempotencyLookup::Miss);
        }
        let stored_fp: String = row.try_get("request_fingerprint").unwrap_or_default();
        if stored_fp != fingerprint_hex {
            return Ok(PgIdempotencyLookup::Conflict);
        }
        let bytes: Vec<u8> = row.try_get("response_bytes").unwrap_or_default();
        Ok(PgIdempotencyLookup::Hit(bytes))
    }

    async fn store_pg(
        pool: &DbPool,
        db_key: &str,
        method: &str,
        user_id: i64,
        fingerprint_hex: &str,
        bytes: &[u8],
    ) -> Result<(), Status> {
        let method_path: String = method.chars().take(255).collect();
        let res = sqlx::query(
            "INSERT INTO grpc_idempotency_keys ( \
                idempotency_key, method_path, user_id, request_fingerprint, response_bytes, expires_at \
             ) \
             VALUES ($1, $2, $3, $4, $5, CURRENT_TIMESTAMP + ($6 * interval '1 second')) \
             ON CONFLICT (idempotency_key) DO UPDATE SET \
                method_path = EXCLUDED.method_path, \
                user_id = EXCLUDED.user_id, \
                request_fingerprint = EXCLUDED.request_fingerprint, \
                response_bytes = EXCLUDED.response_bytes, \
                created_at = CURRENT_TIMESTAMP, \
                expires_at = EXCLUDED.expires_at \
             WHERE grpc_idempotency_keys.expires_at <= CURRENT_TIMESTAMP",
        )
        .bind(db_key)
        .bind(method_path)
        .bind(user_id)
        .bind(fingerprint_hex)
        .bind(bytes)
        .bind(TTL_SECS)
        .execute(pool)
        .await
        .map_err(|e| {
            log::error!("gRPC idempotency store failed: {e}");
            Status::internal("An internal error occurred")
        })?;

        if res.rows_affected() == 0
            && let Ok(PgIdempotencyLookup::Conflict) =
                Self::lookup_pg(pool, db_key, fingerprint_hex).await
        {
            return Err(Status::invalid_argument(
                "request_id already used with different parameters",
            ));
        }

        Ok(())
    }

    /// Runs `f` once per `(user_id, method, request_id)`; a repeat within the
    /// TTL replays the cached response if the serialized request matches, or
    /// returns `INVALID_ARGUMENT` if parameters differ. Concurrent duplicate
    /// calls wait for the in-flight execution instead of double-mutating.
    /// `request_id == ""` bypasses the cache.
    pub async fn run<Req, Res, F, Fut>(
        &self,
        user_id: i64,
        method: &str,
        request_id: &str,
        req: &Req,
        f: F,
    ) -> Result<Response<Res>, Status>
    where
        Req: Message,
        Res: Message + Default,
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = Result<Response<Res>, Status>>,
    {
        if request_id.is_empty() {
            return f().await;
        }
        if request_id.len() > MAX_REQUEST_ID_BYTES {
            return Err(Status::invalid_argument(format!(
                "request_id must not exceed {MAX_REQUEST_ID_BYTES} bytes"
            )));
        }

        let request_id_hash: [u8; 32] = Sha256::digest(request_id.as_bytes()).into();
        let key = (user_id, method.to_string(), request_id_hash);
        let fingerprint: Fingerprint = Sha256::digest(req.encode_to_vec()).into();
        let db_key = Self::db_key(user_id, method, request_id);
        let fingerprint_hex = hex::encode(fingerprint);

        let guard = loop {
            let waiter = {
                let mut state = self
                    .state
                    .lock()
                    .map_err(|_| Status::internal("idempotency cache lock poisoned"))?;

                if let Some(entry) = state.entries.get(&key) {
                    if entry.created_at.elapsed() < TTL {
                        if entry.fingerprint != fingerprint {
                            return Err(Status::invalid_argument(
                                "request_id already used with different parameters",
                            ));
                        }
                        let res = Res::decode(entry.bytes.as_slice()).map_err(|_| {
                            Status::internal("cached idempotent response failed to decode")
                        })?;
                        return Ok(Response::new(res));
                    }
                    state.entries.remove(&key);
                }

                if let Some(rx) = state.inflight.get(&key) {
                    Err(rx.clone())
                } else {
                    let (done_tx, done_rx) = watch::channel(false);
                    state.inflight.insert(key.clone(), done_rx);
                    Ok(InFlightGuard {
                        state: &self.state,
                        key: Some(key.clone()),
                        done_tx,
                    })
                }
            };

            match waiter {
                Ok(guard) => break guard,
                Err(mut rx) => {
                    match tokio::time::timeout(INFLIGHT_WAIT_TIMEOUT, rx.wait_for(|done| *done))
                        .await
                    {
                        Ok(Ok(_)) => {}
                        Ok(Err(_)) => {}
                        Err(_) => {
                            return Err(Status::deadline_exceeded(
                                "timed out waiting for in-flight duplicate request",
                            ));
                        }
                    }
                }
            }
        };

        if let Some(ref pool) = self.pool {
            match Self::lookup_pg(pool, &db_key, &fingerprint_hex).await? {
                PgIdempotencyLookup::Hit(bytes) => {
                    let res = Res::decode(bytes.as_slice()).map_err(|_| {
                        Status::internal("cached idempotent response failed to decode")
                    })?;
                    guard.complete(bytes, fingerprint);
                    return Ok(Response::new(res));
                }
                PgIdempotencyLookup::Conflict => {
                    return Err(Status::invalid_argument(
                        "request_id already used with different parameters",
                    ));
                }
                PgIdempotencyLookup::Miss => {}
            }
        }

        let resp = f().await?;
        let bytes = resp.get_ref().encode_to_vec();
        if let Some(ref pool) = self.pool {
            Self::store_pg(pool, &db_key, method, user_id, &fingerprint_hex, &bytes).await?;
        }
        guard.complete(bytes, fingerprint);
        Ok(resp)
    }

    fn insert_entry(
        entries: &mut HashMap<CacheKey, CacheEntry>,
        key: CacheKey,
        bytes: Vec<u8>,
        fingerprint: Fingerprint,
    ) {
        let user_id = key.0;
        let user_count = entries.keys().filter(|k| k.0 == user_id).count();
        if user_count >= MAX_ENTRIES_PER_USER {
            entries.retain(|k, entry| k.0 != user_id || entry.created_at.elapsed() < TTL);
            let mut user_entries: Vec<(CacheKey, Instant)> = entries
                .iter()
                .filter(|(k, _)| k.0 == user_id)
                .map(|(k, v)| (k.clone(), v.created_at))
                .collect();
            if user_entries.len() >= MAX_ENTRIES_PER_USER {
                user_entries.sort_by_key(|(_, at)| *at);
                let remove_count = user_entries
                    .len()
                    .saturating_sub(MAX_ENTRIES_PER_USER - 1)
                    .max(1);
                for (old_key, _) in user_entries.into_iter().take(remove_count) {
                    entries.remove(&old_key);
                }
            }
        }
        if entries.len() >= MAX_ENTRIES {
            entries.retain(|_, entry| entry.created_at.elapsed() < TTL);
            if entries.len() >= MAX_ENTRIES
                && let Some(cutoff) = Instant::now().checked_sub(TTL / 2)
            {
                entries.retain(|_, entry| entry.created_at > cutoff);
            }
            if entries.len() >= MAX_ENTRIES {
                let mut by_age: Vec<(CacheKey, Instant)> = entries
                    .iter()
                    .map(|(k, v)| (k.clone(), v.created_at))
                    .collect();
                by_age.sort_by_key(|(_, at)| *at);
                let target_remove = entries.len().saturating_sub((MAX_ENTRIES * 3) / 4).max(1);
                for (old_key, _) in by_age.into_iter().take(target_remove) {
                    entries.remove(&old_key);
                }
            }
        }
        entries.insert(
            key,
            CacheEntry {
                bytes,
                fingerprint,
                created_at: Instant::now(),
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[derive(Clone, PartialEq, Message)]
    struct TestReq {
        #[prost(string, tag = "1")]
        value: String,
    }

    #[derive(Clone, PartialEq, Message)]
    struct TestRes {
        #[prost(int64, tag = "1")]
        count: i64,
    }

    #[tokio::test]
    async fn replays_for_same_user_and_isolates_different_users() {
        let cache = IdempotencyCache::default();
        let calls = Arc::new(AtomicUsize::new(0));
        let req = TestReq {
            value: "same".into(),
        };

        let r1 = cache
            .run(1, "Op", "k1", &req, || async {
                let n = calls.fetch_add(1, Ordering::SeqCst) + 1;
                Ok(Response::new(TestRes { count: n as i64 }))
            })
            .await
            .unwrap();
        let r2 = cache
            .run(1, "Op", "k1", &req, || async {
                let n = calls.fetch_add(1, Ordering::SeqCst) + 1;
                Ok(Response::new(TestRes { count: n as i64 }))
            })
            .await
            .unwrap();
        let r3 = cache
            .run(2, "Op", "k1", &req, || async {
                let n = calls.fetch_add(1, Ordering::SeqCst) + 1;
                Ok(Response::new(TestRes { count: n as i64 }))
            })
            .await
            .unwrap();

        assert_eq!(r1.into_inner().count, 1);
        assert_eq!(r2.into_inner().count, 1);
        assert_eq!(r3.into_inner().count, 2);
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn rejects_reused_request_id_with_different_payload() {
        let cache = IdempotencyCache::default();
        let req1 = TestReq { value: "a".into() };
        let req2 = TestReq { value: "b".into() };

        cache
            .run(1, "Op", "k2", &req1, || async {
                Ok(Response::new(TestRes { count: 1 }))
            })
            .await
            .unwrap();

        let err = cache
            .run(1, "Op", "k2", &req2, || async {
                Ok(Response::new(TestRes { count: 2 }))
            })
            .await
            .unwrap_err();
        assert_eq!(err.code(), tonic::Code::InvalidArgument);
    }

    #[tokio::test]
    async fn deduplicates_concurrent_retries_single_flight() {
        let cache = Arc::new(IdempotencyCache::default());
        let calls = Arc::new(AtomicUsize::new(0));
        let req = TestReq {
            value: "race".into(),
        };

        let c1 = Arc::clone(&cache);
        let q1 = Arc::clone(&calls);
        let r1_req = req.clone();
        let h1 = tokio::spawn(async move {
            c1.run(1, "Op", "k3", &r1_req, || async {
                tokio::time::sleep(Duration::from_millis(40)).await;
                let n = q1.fetch_add(1, Ordering::SeqCst) + 1;
                Ok(Response::new(TestRes { count: n as i64 }))
            })
            .await
        });

        tokio::time::sleep(Duration::from_millis(10)).await;
        let r2 = cache
            .run(1, "Op", "k3", &req, || async {
                let n = calls.fetch_add(1, Ordering::SeqCst) + 1;
                Ok(Response::new(TestRes { count: n as i64 }))
            })
            .await
            .unwrap();
        let r1 = h1.await.unwrap().unwrap();

        assert_eq!(r1.into_inner().count, 1);
        assert_eq!(r2.into_inner().count, 1);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn capacity_eviction_does_not_underflow_and_bounds_size() {
        let mut entries = HashMap::new();
        for i in 0..=(MAX_ENTRIES + 5) {
            let key_hash: [u8; 32] = Sha256::digest(format!("req-{i}").as_bytes()).into();
            let user_id = (i / (MAX_ENTRIES_PER_USER / 2)) as i64 + 1;
            IdempotencyCache::insert_entry(
                &mut entries,
                (user_id, "Op".to_string(), key_hash),
                vec![1],
                [0u8; 32],
            );
        }
        assert!(entries.len() <= MAX_ENTRIES);
    }

    #[test]
    fn per_user_cap_evicts_only_noisy_users_entries() {
        let mut entries = HashMap::new();
        let victim_hash: [u8; 32] = Sha256::digest(b"victim").into();
        IdempotencyCache::insert_entry(
            &mut entries,
            (2, "Op".to_string(), victim_hash),
            vec![9],
            [0u8; 32],
        );
        for i in 0..=(MAX_ENTRIES_PER_USER + 25) {
            let key_hash: [u8; 32] = Sha256::digest(format!("noisy-{i}").as_bytes()).into();
            IdempotencyCache::insert_entry(
                &mut entries,
                (1, "Op".to_string(), key_hash),
                vec![1],
                [0u8; 32],
            );
        }
        let user1_count = entries.keys().filter(|k| k.0 == 1).count();
        assert!(user1_count <= MAX_ENTRIES_PER_USER);
        assert!(entries.contains_key(&(2, "Op".to_string(), victim_hash)));
    }

    #[tokio::test]
    async fn rejects_overlong_request_id() {
        let cache = IdempotencyCache::default();
        let req = TestReq { value: "x".into() };
        let long_id = "a".repeat(MAX_REQUEST_ID_BYTES + 1);
        let err = cache
            .run(1, "Op", &long_id, &req, || async {
                Ok(Response::new(TestRes { count: 1 }))
            })
            .await
            .unwrap_err();
        assert_eq!(err.code(), tonic::Code::InvalidArgument);
    }

    #[tokio::test]
    async fn inflight_waiter_wakes_and_recovers_after_leader_error() {
        let cache = Arc::new(IdempotencyCache::default());
        let req = TestReq {
            value: "retry-after-fail".into(),
        };

        let c1 = Arc::clone(&cache);
        let req1 = req.clone();
        let leader = tokio::spawn(async move {
            c1.run(1, "Op", "k-err", &req1, || async {
                tokio::time::sleep(Duration::from_millis(30)).await;
                Err::<Response<TestRes>, _>(Status::unavailable("transient"))
            })
            .await
        });

        tokio::time::sleep(Duration::from_millis(10)).await;
        let follower = cache
            .run(1, "Op", "k-err", &req, || async {
                Ok(Response::new(TestRes { count: 42 }))
            })
            .await
            .expect("follower must wake promptly after leader fails and run its own attempt");

        assert!(leader.await.unwrap().is_err());
        assert_eq!(follower.into_inner().count, 42);
    }

    mod property_tests {
        use super::*;
        use proptest::prelude::*;

        proptest! {
            #![proptest_config(ProptestConfig::with_cases(32))]

            #[test]
            fn prop_idempotency_isolates_users_and_detects_payload_mismatch(
                user_a in 1i64..=10_000,
                user_offset in 1i64..=10_000,
                req_id in "[a-zA-Z0-9_-]{1,32}",
                val_a in "[a-zA-Z0-9]{1,20}",
                val_suffix in "[a-zA-Z0-9]{1,8}",
            ) {
                let user_b = user_a + user_offset;
                let val_b = format!("{val_a}_{val_suffix}");
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .expect("tokio current_thread runtime");

                rt.block_on(async move {
                    let cache = IdempotencyCache::default();
                    let calls = AtomicUsize::new(0);
                    let req_a = TestReq { value: val_a };
                    let req_b = TestReq { value: val_b };

                    let r1 = cache
                        .run(user_a, "Op", &req_id, &req_a, || async {
                            let n = calls.fetch_add(1, Ordering::SeqCst) + 1;
                            Ok(Response::new(TestRes { count: n as i64 }))
                        })
                        .await
                        .expect("initial execution")
                        .into_inner()
                        .count;
                    let r2 = cache
                        .run(user_a, "Op", &req_id, &req_a, || async {
                            let n = calls.fetch_add(1, Ordering::SeqCst) + 1;
                            Ok(Response::new(TestRes { count: n as i64 }))
                        })
                        .await
                        .expect("replay succeeds")
                        .into_inner()
                        .count;
                    prop_assert_eq!(r1, 1);
                    prop_assert_eq!(r2, 1);
                    prop_assert_eq!(calls.load(Ordering::SeqCst), 1);

                    let conflict = cache
                        .run(user_a, "Op", &req_id, &req_b, || async {
                            Ok(Response::new(TestRes { count: 99 }))
                        })
                        .await
                        .expect_err("payload mismatch must fail");
                    prop_assert_eq!(conflict.code(), tonic::Code::InvalidArgument);

                    let r_other_user = cache
                        .run(user_b, "Op", &req_id, &req_a, || async {
                            let n = calls.fetch_add(1, Ordering::SeqCst) + 1;
                            Ok(Response::new(TestRes { count: n as i64 }))
                        })
                        .await
                        .expect("distinct user runs independently")
                        .into_inner()
                        .count;
                    prop_assert_eq!(r_other_user, 2);
                    prop_assert_eq!(calls.load(Ordering::SeqCst), 2);
                    Ok(())
                })?;
            }
        }
    }
}
