//! The production adapters of the ports that are not the store: the system clock, ids, secrets from
//! the operating system's random source, SHA-256 hashes, the broadcast that wakes the followers
//! of a project's event log, and the timer that spaces writes to the tracker.

use std::panic::resume_unwind;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use rand::Rng;
use sha2::{Digest, Sha256};
use time::OffsetDateTime;
use tokio::sync::broadcast;
use tokio::task::spawn_blocking;

use async_trait::async_trait;

use yw_app::ports::{Clock, EventNotifier, IdGen, Offload, Pacer, TokenGenerator, TokenHasher};
use yw_app::token::{SecretToken, TokenHash};
use yw_domain::ids::{EventId, ProjectId};
use yw_domain::notify::ConfirmCode;

use crate::fields::MAX_RECORD_ID;

/// The system's clock, in UTC.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> OffsetDateTime {
        OffsetDateTime::now_utc()
    }
}

/// Waits on the runtime's timer.
#[derive(Debug, Default, Clone, Copy)]
pub struct TimerPacer;

#[async_trait]
impl Pacer for TimerPacer {
    async fn wait(&self, wait: time::Duration) {
        if let Ok(wait) = std::time::Duration::try_from(wait) {
            tokio::time::sleep(wait).await;
        }
    }
}

/// Runs work on the runtime's threads for work that takes long.
#[derive(Debug, Default, Clone, Copy)]
pub struct BlockingThreads;

#[async_trait]
impl Offload for BlockingThreads {
    async fn run(&self, work: Box<dyn FnOnce() + Send>) {
        if let Err(error) = spawn_blocking(work).await
            && error.is_panic()
        {
            resume_unwind(error.into_panic());
        }
    }
}

/// Ids taken from the microseconds since 1970, never handed out twice by one process: each id is
/// the current microsecond or one more than the last id, whichever is larger.
///
/// A new process starts at the current microsecond, past every id an earlier one handed out, as
/// long as the system clock was not set back and no earlier process drew ids faster than one per
/// microsecond until the moment it stopped. Every id stays below 2^53, so a JSON reader that keeps
/// numbers as doubles reads it exactly, until the year 2255; it stays within `1..=i64::MAX` for far
/// longer.
#[derive(Debug, Default)]
pub struct TimeIds {
    last: AtomicU64,
}

impl TimeIds {
    fn now_micros() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(1, |since| {
                u64::try_from(since.as_micros()).unwrap_or(u64::MAX)
            })
    }
}

impl IdGen for TimeIds {
    fn next(&self) -> u64 {
        let now = Self::now_micros().clamp(1, MAX_RECORD_ID);
        let mut last = self.last.load(Ordering::SeqCst);
        loop {
            let id = now.max(last.saturating_add(1)).min(MAX_RECORD_ID);
            match self
                .last
                .compare_exchange(last, id, Ordering::SeqCst, Ordering::SeqCst)
            {
                Ok(_) => return id,
                Err(seen) => last = seen,
            }
        }
    }
}

/// Secrets of 256 bits from the thread-local generator, which the operating system's random source
/// seeds and reseeds.
#[derive(Debug, Default, Clone, Copy)]
pub struct OsTokens;

impl TokenGenerator for OsTokens {
    fn generate(&self) -> SecretToken {
        let mut bits = [0u8; 32];
        rand::rng().fill_bytes(&mut bits);
        SecretToken::from_random(&bits)
    }
}

/// SHA-256 in lower-case hex, of a secret's text or of a confirmation code. A fast hash is the right
/// one: a secret carries 256 random bits, so there is nothing to guess, and a code carries 50 and is
/// refused after 15 minutes or 5 wrong tries, long before a guess of its hash could find it.
#[derive(Debug, Default, Clone, Copy)]
pub struct Sha256Hasher;

impl TokenHasher for Sha256Hasher {
    fn hash(&self, token: &SecretToken) -> TokenHash {
        sha256_hex(token.expose())
    }

    /// SHA-256 of `confirm:` and the code: the prefix keeps a code's hash apart from every
    /// secret's, whose text starts with the secret marker instead.
    fn hash_code(&self, code: &ConfirmCode) -> TokenHash {
        sha256_hex(&format!("confirm:{}", code.expose()))
    }
}

/// SHA-256 of a text, in lower-case hex.
fn sha256_hex(text: &str) -> TokenHash {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let digest = Sha256::digest(text.as_bytes());
    let mut hex = String::with_capacity(64);
    for byte in digest.iter() {
        hex.push(char::from(HEX[usize::from(byte >> 4)]));
        hex.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    TokenHash::new(hex)
}

/// A project's log grew up to `last`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Wakeup {
    /// The project.
    pub project: ProjectId,
    /// Its newest event.
    pub last: EventId,
}

/// Wakes every subscriber after a commit that appended events. A subscriber that falls behind
/// misses wake-ups, not events: it reads the events from the store by cursor.
#[derive(Debug, Clone)]
pub struct BroadcastNotifier {
    sender: broadcast::Sender<Wakeup>,
}

impl BroadcastNotifier {
    /// A notifier that holds up to `capacity` wake-ups for a slow subscriber.
    pub fn new(capacity: usize) -> Self {
        let (sender, _) = broadcast::channel(capacity.max(1));
        Self { sender }
    }

    /// A new subscriber, woken by every notification from now on.
    pub fn subscribe(&self) -> broadcast::Receiver<Wakeup> {
        self.sender.subscribe()
    }
}

impl EventNotifier for BroadcastNotifier {
    fn notify(&self, project: ProjectId, last: EventId) {
        // Nobody listening is the normal case between subscribers; the wake-up is then not needed.
        let _ = self.sender.send(Wakeup { project, last });
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::sync::Arc;

    use super::*;

    #[test]
    fn ids_grow_and_fit_in_63_bits() {
        let ids = TimeIds::default();
        let mut previous = 0;
        for _ in 0..10_000 {
            let id = ids.next();
            assert!(id > previous);
            assert!((1..=MAX_RECORD_ID).contains(&id));
            assert!(id < 1 << 53);
            previous = id;
        }
    }

    #[test]
    fn ids_are_unique_across_threads() {
        let ids = Arc::new(TimeIds::default());
        let handles: Vec<_> = (0..8)
            .map(|_| {
                let ids = ids.clone();
                std::thread::spawn(move || (0..1_000).map(|_| ids.next()).collect::<Vec<_>>())
            })
            .collect();
        let mut seen = HashSet::new();
        for handle in handles {
            for id in handle.join().unwrap() {
                assert!(seen.insert(id));
            }
        }
        assert_eq!(seen.len(), 8_000);
    }

    #[test]
    fn secrets_have_the_marker_and_differ() {
        let tokens = OsTokens;
        let (a, b) = (tokens.generate(), tokens.generate());
        assert!(a.expose().starts_with("yw_"));
        assert_eq!(a.expose().len(), 3 + 43);
        assert_ne!(a, b);
        assert!(SecretToken::parse(a.expose()).is_ok());
    }

    #[test]
    fn the_hash_is_sha256_hex() {
        let token = SecretToken::from_random(&[0; 32]);
        let hash = Sha256Hasher.hash(&token);
        assert_eq!(hash.as_str().len(), 64);
        assert_eq!(hash, Sha256Hasher.hash(&token));
        assert_ne!(hash, Sha256Hasher.hash(&SecretToken::from_random(&[1; 32])));
        let expected: String = Sha256::digest(token.expose().as_bytes())
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        assert_eq!(hash.as_str(), expected);
    }

    #[tokio::test]
    async fn a_subscriber_is_woken() {
        let notifier = BroadcastNotifier::new(16);
        let mut subscriber = notifier.subscribe();
        notifier.notify(ProjectId(1), EventId(7));
        assert_eq!(
            subscriber.recv().await.unwrap(),
            Wakeup {
                project: ProjectId(1),
                last: EventId(7)
            }
        );
        drop(subscriber);
        notifier.notify(ProjectId(1), EventId(8));
    }
}
