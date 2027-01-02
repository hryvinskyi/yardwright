//! In-memory implementations of every port, for tests of this crate and of the crates that drive its
//! use cases. They behave as the real adapters promise to: the store runs one transaction at a time,
//! keeps nothing of one that did not commit and refuses to commit records that refer to missing
//! ones, ids are never reused and stay within the range the id port allows, equal secrets hash
//! equally. The outside channels and the bot's inbox answer what the test scripted, and remember
//! what they were sent. The archives keep the projects that arrive in stores of their own and note
//! the files that stand, writing none.

mod archives;
mod erasing;
mod sealer;
mod store;
mod tracker;
mod tracker_reads;

pub use archives::{ArchiveCall, ArchiveStep, FakeArchives};
pub use erasing::ScriptedErasing;
pub use sealer::FakeSealer;
pub use store::MemoryStore;
pub use tracker::{FakeBoardCatalog, FakeIssue, FakeTracker, Gate, Scripted, TrackerCall};
pub use tracker_reads::{FakeForge, FakeIngest, ReadCall};

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;

use time::{Duration, OffsetDateTime};

use yw_domain::hot_rule::HotRuleRegistry;
use yw_domain::ids::{EventId, ProjectId};
use yw_domain::item::AttachedFile;
use yw_domain::member::ExternalLogin;
use yw_domain::notify::{ChannelAddress, ChannelKind, ConfirmCode, SendFailureKind};
use yw_domain::ref_scheme::RefSchemeRegistry;

use crate::dependencies::Dependencies;
use crate::ports::{
    ChannelRegistry, ChannelSender, Clock, EmbedError, Embedder, EventNotifier, FailureReason,
    IdGen, ItemScope, ItemSimilarity, JointLook, JointText, JointTexts, JointTurn, Letter,
    LinkInbox, LinkUpdate, Mailer, ModelId, Offload, Outgoing, Pacer, SendFailure, SimilarItem,
    SimilarTo, SimilarityError, StoreError, StoreResult, TextRole, TokenGenerator, TokenHasher,
    TokenVerifier, TrackerOff, TrackerTokens, Vector, Verified, VerifyError,
};
use crate::token::{SecretToken, TokenHash};
use crate::tracker_token::TrackerToken;

/// A clock that stands still until moved, unless it is set to run.
#[derive(Debug)]
pub struct FixedClock {
    now: Mutex<OffsetDateTime>,
    tick: Mutex<Duration>,
}

impl FixedClock {
    /// A clock showing `at`.
    pub fn new(at: OffsetDateTime) -> Self {
        Self {
            now: Mutex::new(at),
            tick: Mutex::new(Duration::ZERO),
        }
    }

    /// Lets the time pass from now on: each reading is `tick` later than the one before it.
    pub fn run_by(&self, tick: Duration) {
        *self.tick.lock().unwrap_or_else(PoisonError::into_inner) = tick;
    }

    /// Sets the time.
    pub fn set(&self, at: OffsetDateTime) {
        *self.now.lock().unwrap_or_else(PoisonError::into_inner) = at;
    }

    /// Moves the time forward.
    pub fn advance(&self, by: Duration) {
        let mut now = self.now.lock().unwrap_or_else(PoisonError::into_inner);
        *now += by;
    }
}

impl Clock for FixedClock {
    fn now(&self) -> OffsetDateTime {
        let tick = *self.tick.lock().unwrap_or_else(PoisonError::into_inner);
        let mut now = self.now.lock().unwrap_or_else(PoisonError::into_inner);
        *now += tick;
        *now
    }
}

/// A pacer that waits by moving `clock` forward, at once, and keeps every wait it was asked for.
#[derive(Debug)]
pub struct FakePacer {
    clock: Arc<FixedClock>,
    waits: Mutex<Vec<Duration>>,
}

impl FakePacer {
    /// A pacer moving `clock`.
    pub fn new(clock: Arc<FixedClock>) -> Self {
        Self {
            clock,
            waits: Mutex::new(Vec::new()),
        }
    }

    /// Every wait asked for, in order.
    pub fn waits(&self) -> Vec<Duration> {
        self.waits
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

#[async_trait]
impl Pacer for FakePacer {
    async fn wait(&self, wait: Duration) {
        self.waits
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(wait);
        self.clock.advance(wait);
    }
}

/// Runs everything where it is asked for.
#[derive(Debug, Default, Clone, Copy)]
pub struct InPlace;

#[async_trait]
impl Offload for InPlace {
    async fn run(&self, work: Box<dyn FnOnce() + Send>) {
        work();
    }
}

/// Takes no joint text, for whoever tests nothing that is written live.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoJointTexts;

impl NoJointTexts {
    fn refused<T>() -> StoreResult<T> {
        Err(StoreError::Corrupt {
            what: "a joint text where none is expected".to_owned(),
        })
    }
}

impl JointTexts for NoJointTexts {
    fn number(&self) -> u64 {
        0
    }

    fn begin(&self, _: &str, _: u64) -> StoreResult<Vec<u8>> {
        Self::refused()
    }

    fn turn_into(&self, _: &[u8], _: &str, _: u64) -> StoreResult<Option<JointTurn>> {
        Self::refused()
    }

    fn gather(&self, _: &[u8], _: &[&[u8]]) -> StoreResult<JointText> {
        Self::refused()
    }

    fn look(&self, _: &[u8], _: &[&[u8]], _: &[u8], _: u64) -> StoreResult<JointLook> {
        Self::refused()
    }
}

/// Ids 1, 2, 3, … in the order asked: never 0, and far below `i64::MAX` for any test's length.
#[derive(Debug, Default)]
pub struct SequentialIds {
    last: AtomicU64,
}

impl IdGen for SequentialIds {
    fn next(&self) -> u64 {
        self.last.fetch_add(1, Ordering::SeqCst) + 1
    }
}

/// Distinct, predictable secrets: the n-th one carries n in its first random bits, so each has its
/// own prefix.
#[derive(Debug, Default)]
pub struct CountingTokens {
    issued: AtomicU64,
}

impl TokenGenerator for CountingTokens {
    fn generate(&self) -> SecretToken {
        let n = self.issued.fetch_add(1, Ordering::SeqCst) + 1;
        let mut bits = [0x5a; 32];
        bits[..8].copy_from_slice(&n.to_le_bytes());
        SecretToken::from_random(&bits)
    }
}

/// A hasher whose hash is the secret written backwards behind a marker: equal secrets hash equally,
/// and no hash equals its secret.
#[derive(Debug, Default)]
pub struct ReversingHasher;

impl TokenHasher for ReversingHasher {
    fn hash(&self, token: &SecretToken) -> TokenHash {
        TokenHash::new(format!(
            "hash:{}",
            token.expose().chars().rev().collect::<String>()
        ))
    }

    fn hash_code(&self, code: &ConfirmCode) -> TokenHash {
        TokenHash::new(format!(
            "code:{}",
            code.expose().chars().rev().collect::<String>()
        ))
    }
}

/// A notifier that remembers every call.
#[derive(Debug, Default)]
pub struct RecordingNotifier {
    calls: Mutex<Vec<(ProjectId, EventId)>>,
}

impl RecordingNotifier {
    /// Every call so far, oldest first.
    pub fn calls(&self) -> Vec<(ProjectId, EventId)> {
        self.calls
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl EventNotifier for RecordingNotifier {
    fn notify(&self, project: ProjectId, last: EventId) {
        self.calls
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((project, last));
    }
}

/// One call a [`RecordingSender`] received, and how it answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SentCall {
    /// Where it was to go.
    pub to: ChannelAddress,
    /// What was to go there.
    pub what: Outgoing,
    /// Whether the channel took it.
    pub taken: bool,
}

/// A channel of one kind that answers each send with the next answer a test scripted, and takes
/// every send once the script is spent; it remembers every call.
#[derive(Debug)]
pub struct RecordingSender {
    kind: ChannelKind,
    answers: Mutex<VecDeque<Result<(), SendFailure>>>,
    calls: Mutex<Vec<SentCall>>,
}

impl RecordingSender {
    /// A channel of `kind` that takes everything until told otherwise.
    pub fn new(kind: ChannelKind) -> Self {
        Self {
            kind,
            answers: Mutex::new(VecDeque::new()),
            calls: Mutex::new(Vec::new()),
        }
    }

    /// Queues answers for the next sends, in order.
    pub fn answer(&self, answers: impl IntoIterator<Item = Result<(), SendFailure>>) {
        self.answers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .extend(answers);
    }

    /// Every call so far, oldest first.
    pub fn calls(&self) -> Vec<SentCall> {
        self.calls
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// What the channel took, oldest first.
    pub fn taken(&self) -> Vec<SentCall> {
        self.calls().into_iter().filter(|call| call.taken).collect()
    }
}

#[async_trait]
impl ChannelSender for RecordingSender {
    fn kind(&self) -> ChannelKind {
        self.kind
    }

    async fn send(&self, to: &ChannelAddress, what: &Outgoing) -> Result<(), SendFailure> {
        let answer = self
            .answers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pop_front()
            .unwrap_or(Ok(()));
        self.calls
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(SentCall {
                to: to.clone(),
                what: what.clone(),
                taken: answer.is_ok(),
            });
        answer
    }
}

/// A bot's inbox that repeats a scripted batch until it is acknowledged, and counts its reads.
#[derive(Debug)]
pub struct ScriptedInbox {
    bot_name: String,
    inbox: Mutex<ScriptedUpdates>,
    reads: AtomicUsize,
}

#[derive(Debug, Default)]
struct ScriptedUpdates {
    batches: VecDeque<Result<Vec<LinkUpdate>, SendFailure>>,
    pending: Vec<crate::ports::InboxUpdate>,
    last: i64,
}

impl ScriptedInbox {
    /// An empty inbox of the bot of this name.
    pub fn new(bot_name: &str) -> Self {
        Self {
            bot_name: bot_name.to_owned(),
            inbox: Mutex::new(ScriptedUpdates::default()),
            reads: AtomicUsize::new(0),
        }
    }

    /// Queues a batch after those already in the inbox.
    pub fn deliver(&self, batch: Result<Vec<LinkUpdate>, SendFailure>) {
        self.inbox
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .batches
            .push_back(batch);
    }

    /// How many times it was read.
    pub fn reads(&self) -> usize {
        self.reads.load(Ordering::SeqCst)
    }
}

#[async_trait]
impl LinkInbox for ScriptedInbox {
    fn bot_name(&self) -> &str {
        &self.bot_name
    }

    async fn updates(&self) -> Result<Vec<crate::ports::InboxUpdate>, SendFailure> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        let mut inbox = self.inbox.lock().unwrap_or_else(PoisonError::into_inner);
        if inbox.pending.is_empty()
            && let Some(batch) = inbox.batches.pop_front()
        {
            for message in batch? {
                inbox.last += 1;
                let position = inbox.last;
                inbox.pending.push(crate::ports::InboxUpdate {
                    position,
                    message: Some(message),
                });
            }
        }
        Ok(inbox.pending.clone())
    }

    async fn acknowledge(&self, position: i64) -> Result<(), SendFailure> {
        self.inbox
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pending
            .retain(|update| update.position > position);
        Ok(())
    }
}

/// A model whose vectors a test chooses: a text lies on the axis of the first group of phrases it
/// holds (compared without case), and at the origin, close to no text, when it holds none; so texts
/// sharing no word lie together when the test puts their phrases in one group. It remembers every
/// text it embedded and the role it was given.
#[derive(Debug)]
pub struct KeywordEmbedder {
    model: ModelId,
    axes: Vec<Vec<String>>,
    embedded: Mutex<Vec<(String, TextRole)>>,
}

impl KeywordEmbedder {
    /// A model of this id over these groups of phrases, one axis per group.
    pub fn new(model: ModelId, axes: &[&[&str]]) -> Self {
        Self {
            model,
            axes: axes
                .iter()
                .map(|phrases| phrases.iter().map(|phrase| phrase.to_lowercase()).collect())
                .collect(),
            embedded: Mutex::new(Vec::new()),
        }
    }

    /// Every text embedded so far, oldest first.
    pub fn embedded(&self) -> Vec<String> {
        self.calls().into_iter().map(|(text, _)| text).collect()
    }

    /// Every text embedded so far with the role it was given, oldest first.
    pub fn calls(&self) -> Vec<(String, TextRole)> {
        self.embedded
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn place(&self, text: &str) -> Result<Vector, EmbedError> {
        let text = text.to_lowercase();
        let axis = self
            .axes
            .iter()
            .position(|phrases| phrases.iter().any(|phrase| text.contains(phrase.as_str())));
        let mut values = vec![0.0; self.axes.len()];
        if let Some(value) = axis.and_then(|axis| values.get_mut(axis)) {
            *value = 1.0;
        }
        Vector::new(values).map_err(|error| EmbedError::Failed(Box::new(error)))
    }
}

#[async_trait]
impl Embedder for KeywordEmbedder {
    fn model(&self) -> ModelId {
        self.model.clone()
    }

    async fn embed(&self, texts: &[String], role: TextRole) -> Result<Vec<Vector>, EmbedError> {
        self.embedded
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .extend(texts.iter().map(|text| (text.clone(), role)));
        texts.iter().map(|text| self.place(text)).collect()
    }
}

/// One question a [`ScriptedSimilarity`] was asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SimilarityAsk {
    /// The project.
    pub project: ProjectId,
    /// What similar items were looked for to.
    pub to: SimilarTo,
    /// Which items were looked at.
    pub scope: ItemScope,
    /// How many were wanted at most.
    pub limit: usize,
}

/// Similar items as a test scripted them: every question is answered with the scripted items in
/// the scope asked, up to the limit asked, and remembered.
#[derive(Debug, Default)]
pub struct ScriptedSimilarity {
    answers: Mutex<Vec<(ItemScope, SimilarItem)>>,
    asked: Mutex<Vec<SimilarityAsk>>,
}

impl ScriptedSimilarity {
    /// Answers `item` with `score` to every question that looks at `scope`.
    pub fn answer(&self, scope: ItemScope, item: SimilarItem) {
        self.answers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((scope, item));
    }

    /// Every question asked so far, oldest first.
    pub fn asked(&self) -> Vec<SimilarityAsk> {
        self.asked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

#[async_trait]
impl ItemSimilarity for ScriptedSimilarity {
    async fn similar(
        &self,
        project: ProjectId,
        to: &SimilarTo,
        scope: ItemScope,
        limit: usize,
    ) -> Result<Vec<SimilarItem>, SimilarityError> {
        self.asked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(SimilarityAsk {
                project,
                to: to.clone(),
                scope,
                limit,
            });
        Ok(self
            .answers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .filter(|(answered, _)| *answered == scope)
            .map(|(_, item)| *item)
            .take(limit)
            .collect())
    }
}

/// A mail server that keeps what it is sent, or refuses it as the test says.
#[derive(Debug, Default)]
pub struct FakeMailer {
    sent: Mutex<Vec<Letter>>,
    refuses: Mutex<Option<SendFailure>>,
    busy_for: Mutex<u32>,
    is_mute: AtomicBool,
}

impl FakeMailer {
    /// Takes every letter from now on without an answer that says so.
    pub fn answer_no_more(&self) {
        self.is_mute.store(true, Ordering::Relaxed);
    }

    /// Cannot take the next letters, this many of them, and takes the ones after.
    pub fn be_busy_for(&self, letters: u32) {
        *self.busy_for.lock().unwrap_or_else(PoisonError::into_inner) = letters;
    }

    /// Refuses every letter from now on, with this failure; takes them again on `None`.
    pub fn refuse(&self, failure: Option<SendFailure>) {
        *self.refuses.lock().unwrap_or_else(PoisonError::into_inner) = failure;
    }

    /// Every letter it took, oldest first.
    pub fn sent(&self) -> Vec<Letter> {
        self.sent
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

#[async_trait]
impl Mailer for FakeMailer {
    async fn send(&self, letter: &Letter) -> Result<(), SendFailure> {
        let refuses = *self.refuses.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(failure) = refuses {
            return Err(failure);
        }
        let mut busy_for = self.busy_for.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(left) = busy_for.checked_sub(1) {
            *busy_for = left;
            return Err(SendFailure {
                kind: SendFailureKind::Transient,
                reason: FailureReason::Timeout,
            });
        }
        self.sent
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(letter.clone());
        if self.is_mute.load(Ordering::Relaxed) {
            return Err(SendFailure {
                kind: SendFailureKind::Transient,
                reason: FailureReason::Unanswered,
            });
        }
        Ok(())
    }
}

/// One fake of every port, kept so a test can move the clock, read the store and see the
/// notifications after driving the use cases built from [`Fakes::dependencies`].
#[derive(Clone)]
pub struct Fakes {
    /// The store.
    pub store: Arc<MemoryStore>,
    /// The clock.
    pub clock: Arc<FixedClock>,
    /// The id generator.
    pub ids: Arc<SequentialIds>,
    /// The secret generator.
    pub tokens: Arc<CountingTokens>,
    /// The hasher.
    pub hasher: Arc<ReversingHasher>,
    /// The notifier.
    pub notifier: Arc<RecordingNotifier>,
    /// The similar items, as the test scripts them; none until it does.
    pub similarity: Arc<ScriptedSimilarity>,
    /// The tracker's writes.
    pub tracker: Arc<FakeTracker>,
    /// The tracker's boards.
    pub boards: Arc<FakeBoardCatalog>,
    /// The stand-in for what the ingest reads from the tracker.
    pub ingest: Arc<FakeIngest>,
    /// The stand-in for what the forge reads from the tracker.
    pub forge: Arc<FakeForge>,
    /// The erasing of projects, as the test scripts it.
    pub erasing: Arc<ScriptedErasing>,
    /// The waits between writes under one token, and between parts of an erasing, which move the clock.
    pub pacer: Arc<FakePacer>,
}

impl Fakes {
    /// Fresh fakes with the clock at `at`.
    pub fn new(at: OffsetDateTime) -> Self {
        let clock = Arc::new(FixedClock::new(at));
        Self {
            store: Arc::new(MemoryStore::default()),
            erasing: Arc::new(ScriptedErasing::default()),
            pacer: Arc::new(FakePacer::new(clock.clone())),
            clock,
            ids: Arc::new(SequentialIds::default()),
            tokens: Arc::new(CountingTokens::default()),
            hasher: Arc::new(ReversingHasher),
            notifier: Arc::new(RecordingNotifier::default()),
            similarity: Arc::new(ScriptedSimilarity::default()),
            tracker: Arc::new(FakeTracker::default()),
            boards: Arc::new(FakeBoardCatalog::default()),
            ingest: Arc::new(FakeIngest::default()),
            forge: Arc::new(FakeForge::default()),
        }
    }

    /// The fakes as the use cases take them, with the standard hot-rule kinds and reference
    /// schemes, the stand-ins for the tracker's writes and boards, and no tracker tokens kept.
    pub fn dependencies(&self) -> Dependencies {
        Dependencies {
            store: self.store.clone(),
            erasing: self.erasing.clone(),
            similarity: self.similarity.clone(),
            clock: self.clock.clone(),
            ids: self.ids.clone(),
            tokens: self.tokens.clone(),
            hasher: self.hasher.clone(),
            notifier: self.notifier.clone(),
            hot_rules: Arc::new(HotRuleRegistry::standard()),
            ref_schemes: Arc::new(RefSchemeRegistry::standard()),
            channels: Arc::new(ChannelRegistry::default()),
            link_inbox: None,
            mailer: None,
            mail_sign_in: true,
            public_url: None,
            tracker_tokens: TrackerTokens::Off(TrackerOff::NoKey),
            tracker: Some(self.tracker.clone()),
            board_catalog: Some(self.boards.clone()),
            tracker_ingest: Some(self.ingest.clone()),
            tracker_forge: Some(self.forge.clone()),
            review_reader: Some(self.forge.clone()),
            pacer: self.pacer.clone(),
            files_limit: AttachedFile::MOST_IN_PROJECT,
            offload: Arc::new(InPlace),
            packing: self.store.clone(),
            joint_texts: Arc::new(NoJointTexts),
            trial_knowledge: true,
        }
    }
}

/// A stand-in for the tracker that knows the tokens the test names and refuses every other; or,
/// once [`unreachable`](Self::unreachable), cannot be reached at all.
#[derive(Debug, Default)]
pub struct ScriptedVerifier {
    known: Mutex<Vec<KnownToken>>,
    unreachable: AtomicBool,
}

/// A token the stand-in for the tracker takes, and its answer.
#[derive(Debug, Clone)]
struct KnownToken {
    token: String,
    login: String,
    scopes: Option<Vec<String>>,
}

impl ScriptedVerifier {
    /// Takes `token` as signing in as `login`, with `scopes` (`None`: it reports none). A token
    /// named again takes its latest answer. A login that is not a valid one is answered as a
    /// tracker that cannot be reached.
    pub fn accepts(&self, token: &str, login: &str, scopes: Option<&[&str]>) {
        let mut known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        known.retain(|known| known.token != token);
        known.push(KnownToken {
            token: token.to_owned(),
            login: login.to_owned(),
            scopes: scopes.map(|scopes| scopes.iter().map(|scope| (*scope).to_owned()).collect()),
        });
    }

    /// From now on it cannot be reached.
    pub fn unreachable(&self) {
        self.unreachable.store(true, Ordering::SeqCst);
    }
}

#[async_trait]
impl TokenVerifier for ScriptedVerifier {
    async fn whoami(&self, token: &TrackerToken) -> Result<Verified, VerifyError> {
        let unreachable =
            |why: &str| VerifyError::Unreachable(Box::new(std::io::Error::other(why.to_owned())));
        if self.unreachable.load(Ordering::SeqCst) {
            return Err(unreachable("the stand-in for the tracker is unreachable"));
        }
        let known = self
            .known
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .find(|known| known.token == token.expose())
            .cloned()
            .ok_or(VerifyError::Refused)?;
        let login = ExternalLogin::parse(&known.login)
            .map_err(|_| unreachable("the stand-in was scripted with a login that is not valid"))?;
        Ok(Verified {
            login,
            scopes: known.scopes,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_and_secrets_are_never_repeated() {
        let ids = SequentialIds::default();
        assert_eq!((ids.next(), ids.next()), (1, 2));
        let tokens = CountingTokens::default();
        let (a, b) = (tokens.generate(), tokens.generate());
        assert_ne!(a.expose(), b.expose());
        assert_ne!(a.prefix(), b.prefix());
        let hasher = ReversingHasher;
        assert_eq!(
            hasher.hash(&a),
            hasher.hash(&SecretToken::parse(a.expose()).unwrap())
        );
        assert_ne!(hasher.hash(&a).as_str(), a.expose());
    }

    #[test]
    fn the_clock_moves_only_when_told() {
        let clock = FixedClock::new(OffsetDateTime::UNIX_EPOCH);
        assert_eq!(clock.now(), OffsetDateTime::UNIX_EPOCH);
        clock.advance(Duration::minutes(5));
        assert_eq!(
            clock.now(),
            OffsetDateTime::UNIX_EPOCH + Duration::minutes(5)
        );
        clock.set(OffsetDateTime::UNIX_EPOCH);
        assert_eq!(clock.now(), OffsetDateTime::UNIX_EPOCH);
    }
}
