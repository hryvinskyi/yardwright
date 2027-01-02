//! The real yw router over the SQLite store on a temporary file, served on an ephemeral port of
//! the loopback address, for the tests of the crates that talk to it over HTTP. The clock, ids and
//! secrets are the fakes, for the use cases and the router alike, so a test can move time;
//! everything else is the production wiring.
//!
//! Every request the router receives is logged by its path before it is answered, so a test can
//! prove that something made no request, and every answer can be held back by a delay the test
//! sets, so a test can stand in for a slow server.
//!
//! A server started [with channels](TestServer::with_channels) tells its members through Slack,
//! Telegram and mail, each pointed at a stand-in the test reads what was sent to, and runs the
//! notification passes only when the test asks.
//!
//! The server runs on a runtime of its own, so a test may drive it from plain synchronous code (a
//! child process it spawns) or from a runtime of its own. Projects and members are set up through the
//! use cases directly. The admins of a project may make others here.

#![cfg_attr(
    not(test),
    deny(
        clippy::string_slice,
        clippy::wildcard_enum_match_arm,
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        clippy::cast_sign_loss
    )
)]

mod browser;
mod programs;
#[cfg(unix)]
mod publisher;

use std::collections::BTreeSet;
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpListener};
use std::sync::atomic::{AtomicI64, AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration as StdDuration;

use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use futures_util::stream::{self, StreamExt as _};

use serde_json::Value;
use tempfile::TempDir;
use time::macros::datetime;
use time::{Duration, OffsetDateTime};
use tokio::runtime::Runtime;

use yw_app::fakes::{Fakes, ScriptedVerifier};
use yw_app::ports::{Clock, Meaning, StepPage, StepsOf, TokenTools, TrackerOff, TrackerTokens};
use yw_app::public_url::PublicUrl;
use yw_app::use_cases::{
    Addressees, AttachFileInput, ClaimItemInput, CreateMemberInput, FootprintInput,
    FootprintRecorded, InitProjectInput, ItemContextInput, LinkReport, NewMember, NewProjects,
    NotifySweep, PrReport, ReportedEnd, RunOrderAsk, SendReport, StartThreadInput, UseCases,
};
use yw_app::{Actor, Dependencies};
use yw_domain::commit::CommitSha;
use yw_domain::handle::Handle;
use yw_domain::ids::{ItemId, SessionId};
use yw_domain::item::{FileName, SendingKey};
use yw_domain::member::{DisplayName, Role};
use yw_domain::message::{Body, Importance, SessionLabel, Subject};
use yw_domain::paths::RelPath;
use yw_domain::project::ProjectSlug;
use yw_domain::radar::{BranchName, FootprintBase};
use yw_domain::review::PrRef;
use yw_domain::run::changes::RunChanges;
use yw_domain::run::step::RunStep;
use yw_domain::run::view::PictureDigest;
use yw_domain::run::{RunKey, RunReport};
use yw_domain::session::CheckoutToken;
use yw_domain::settings::SettingsDocument;
use yw_fake_endpoints::{FakeHttp, FakeSmtp, HttpAnswer};
use yw_notify::{Secret, SmtpSecurity, SmtpSettings};
use yw_search::{SearchItems, StoredSimilarity};
use yw_server::adapters::BroadcastNotifier;
use yw_server::code_graphs::{CodeGraphs, GraphLimits};
use yw_server::config::{NotifyConfig, SlackConfig, TelegramConfig};
use yw_server::http::{HttpOptions, router};
use yw_server::joint_texts::YjsTexts;
use yw_server::knowledge::{KnowledgeSearch, NotesModel};
use yw_server::live::{LiveDocuments, LiveOptions};
use yw_server::notify::notify_parts;
use yw_server::stream::{EventStreams, Shutdown, StreamOptions};
use yw_server::versions::ClientVersions;
use yw_store_sqlite::SqliteStore;
use yw_token_cipher::{OsNonces, TokenKey, XChaChaSealer};

pub use browser::{Browser, Entered};
pub use programs::copy_program;
#[cfg(unix)]
pub use programs::write_program;
#[cfg(unix)]
pub use publisher::Publisher;
pub use yw_fake_endpoints::Mail;

/// When every test server's clock starts.
pub const START: OffsetDateTime = datetime!(2026-03-02 09:00:00 UTC);

/// The address every notice of a server with channels links below.
pub const PUBLIC_URL: &str = "https://yw.example.com";

/// The username of the Telegram bot of a server with channels.
pub const BOT_NAME: &str = "acme_yw_bot";

/// The stand-ins a server with channels sends to: Slack's Web API, which answers every call with
/// success; Telegram's Bot API, which answers every call with success and no message for the bot
/// unless the test queued one; and a mail server, which takes every mail.
struct Endpoints {
    slack: FakeHttp,
    telegram: FakeHttp,
    smtp: FakeSmtp,
    next_update: AtomicI64,
}

impl Endpoints {
    fn start() -> Setup<Self> {
        Ok(Self {
            slack: FakeHttp::start(HttpAnswer::new(200, r#"{"ok":true}"#))
                .map_err(failed("a stand-in for Slack"))?,
            telegram: FakeHttp::start(HttpAnswer::new(200, r#"{"ok":true,"result":[]}"#))
                .map_err(failed("a stand-in for Telegram"))?,
            smtp: FakeSmtp::start().map_err(failed("a stand-in for a mail server"))?,
            next_update: AtomicI64::new(1),
        })
    }

    /// The configuration of all three channels, pointed at the stand-ins.
    fn config(&self) -> Setup<NotifyConfig> {
        Ok(NotifyConfig {
            public_url: PublicUrl::parse(PUBLIC_URL).map_err(failed("the public address"))?,
            slack: Some(SlackConfig {
                token: Secret::new("xoxb-0000000000-acme"),
                api: self.slack.url(),
            }),
            telegram: Some(TelegramConfig {
                token: Secret::new("123456789:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"),
                name: BOT_NAME.to_owned(),
                api: self.telegram.url(),
            }),
            email: Some(SmtpSettings {
                host: self.smtp.host(),
                port: self.smtp.port(),
                security: SmtpSecurity::None,
                login: None,
                from: "yw <yw@example.com>".to_owned(),
            }),
        })
    }
}

/// The JSON body of a request a stand-in received; `Null` when it is none.
fn json_body(request: &yw_fake_endpoints::HttpRequest) -> Value {
    serde_json::from_str(&request.body_text()).unwrap_or(Value::Null)
}

/// One member, signed in.
#[derive(Clone)]
pub struct Person {
    /// Their handle.
    pub handle: String,
    /// Their token.
    pub token: String,
    actor: Actor,
}

/// Why a test server or one of its fixtures could not be set up.
#[derive(Debug)]
pub struct SetupError(String);

impl std::fmt::Display for SetupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for SetupError {}

/// The result of setting something up.
pub type Setup<T> = Result<T, SetupError>;

/// Turns a failure into a [`SetupError`] saying what could not be set up.
fn failed<E: std::fmt::Debug>(what: &'static str) -> impl FnOnce(E) -> SetupError {
    move |error| SetupError(format!("{what}: {error:?}"))
}

/// The requests a server received and how long it holds back each answer.
#[derive(Default)]
struct Traffic {
    paths: Mutex<Vec<String>>,
    whole: Mutex<Vec<String>>,
    delay_ms: AtomicU64,
    failing: Mutex<Vec<Failing>>,
    meanwhile: Mutex<Vec<Meanwhile>>,
}

/// What happens while the answer of one request is on its way.
struct Meanwhile {
    method: String,
    path: String,
    act: Box<dyn FnOnce() + Send>,
}

/// What goes wrong with one request.
struct Failing {
    method: String,
    path: String,
    fault: Fault,
}

/// How a request fails.
#[derive(Clone, Copy)]
enum Fault {
    /// It is answered with this status and not applied.
    Refused(StatusCode),
    /// It is answered that there is no room for work on graphs of code, and not applied.
    Busy,
    /// It is applied, and its success is answered with a temporary error.
    AnswerLost,
    /// It is applied, and the connection breaks off once half of the answer's body went out.
    BrokenOff,
}

impl Traffic {
    fn paths(&self) -> MutexGuard<'_, Vec<String>> {
        self.paths
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn whole(&self) -> MutexGuard<'_, Vec<String>> {
        self.whole
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// The most of a request body that is read: more than the largest pack of a code graph.
const LOGGED_BODY: usize = 4 * 1024 * 1024;

/// Logs the request's path, and the whole of it — method, path, query, headers and body — waits
/// the delay, then lets the router answer.
async fn record(State(traffic): State<Arc<Traffic>>, request: Request, next: Next) -> Response {
    traffic.paths().push(request.uri().path().to_owned());
    let (parts, body) = request.into_parts();
    let bytes = axum::body::to_bytes(body, LOGGED_BODY)
        .await
        .unwrap_or_default();
    let headers: Vec<String> = parts
        .headers
        .iter()
        .map(|(name, value)| format!("{name}: {}", String::from_utf8_lossy(value.as_bytes())))
        .collect();
    traffic.whole().push(format!(
        "{} {}\n{}\n\n{}",
        parts.method,
        parts.uri,
        headers.join("\n"),
        String::from_utf8_lossy(&bytes)
    ));
    let fault = {
        let mut failing = traffic
            .failing
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        failing
            .iter()
            .position(|it| parts.method.as_str() == it.method && parts.uri.path() == it.path)
            .map(|at| failing.remove(at).fault)
    };
    match fault {
        Some(Fault::Refused(status)) => return refusal_answer(status),
        Some(Fault::Busy) => return busy_answer(),
        Some(Fault::AnswerLost | Fault::BrokenOff) | None => {}
    }
    let request = Request::from_parts(parts, axum::body::Body::from(bytes));
    let delay = traffic.delay_ms.load(Ordering::SeqCst);
    if delay > 0 {
        tokio::time::sleep(StdDuration::from_millis(delay)).await;
    }
    let asked = (request.method().clone(), request.uri().path().to_owned());
    let answer = next.run(request).await;
    let meanwhile = {
        let mut waiting = traffic
            .meanwhile
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let at = waiting
            .iter()
            .position(|it| asked.0.as_str() == it.method && asked.1 == it.path);
        at.map(|at| waiting.remove(at))
    };
    if let Some(meanwhile) = meanwhile {
        let _ = tokio::task::spawn_blocking(meanwhile.act).await;
    }
    match fault {
        Some(Fault::AnswerLost) if answer.status().is_success() => {
            refusal_answer(StatusCode::SERVICE_UNAVAILABLE)
        }
        Some(Fault::BrokenOff) => broken_off(answer).await,
        Some(Fault::Refused(_) | Fault::Busy | Fault::AnswerLost) | None => answer,
    }
}

/// How long the first half of an answer has to go out before its connection breaks off.
const HALF_SENT_WITHIN: StdDuration = StdDuration::from_millis(200);

/// The answer, whose connection breaks off once half of its body went out.
async fn broken_off(answer: Response) -> Response {
    let (mut parts, body) = answer.into_parts();
    let whole = axum::body::to_bytes(body, usize::MAX).await;
    let mut half = whole.unwrap_or_default();
    half.truncate(half.len() / 2);
    let breaks = async {
        tokio::time::sleep(HALF_SENT_WITHIN).await;
        Err(io::Error::from(io::ErrorKind::ConnectionAborted))
    };
    let sent = stream::once(async { Ok(half) }).chain(stream::once(breaks));
    parts.headers.remove(axum::http::header::CONTENT_LENGTH);
    Response::from_parts(parts, axum::body::Body::from_stream(sent))
}

fn refusal_answer(status: StatusCode) -> Response {
    if status == StatusCode::NOT_FOUND {
        return yw_server::error::ApiError::no_route().into_response();
    }
    if status == StatusCode::TOO_MANY_REQUESTS {
        return yw_server::error::ApiError::too_many_attempts(1).into_response();
    }
    (
        status,
        axum::Json(
            serde_json::json!({"error":{"code":"fixture_unavailable","message":"Try again."}}),
        ),
    )
        .into_response()
}

fn busy_answer() -> Response {
    yw_server::error::ApiError::new(
        StatusCode::TOO_MANY_REQUESTS,
        "code_graph_busy",
        "Try again.",
    )
    .with_retry_after(1)
    .into_response()
}

/// A running server.
pub struct TestServer {
    runtime: Runtime,
    fakes: Fakes,
    app: Arc<UseCases>,
    search: Arc<SearchItems>,
    notifier: Arc<BroadcastNotifier>,
    versions: ClientVersions,
    code: CodeGraphs,
    knowledge: KnowledgeSearch,
    shutdown: Mutex<Arc<Shutdown>>,
    address: SocketAddr,
    traffic: Arc<Traffic>,
    endpoints: Option<Endpoints>,
    verifier: Option<Arc<ScriptedVerifier>>,
    _dir: TempDir,
}

/// How a server is started.
#[derive(Default)]
struct Setting {
    versions: ClientVersions,
    /// The stand-ins its members are told through.
    endpoints: Option<Endpoints>,
    /// The stand-in for GitHub that checks the members' tracker tokens.
    verifier: Option<Arc<ScriptedVerifier>>,
    /// Whether it keeps graphs of code.
    keeps_graphs: bool,
    /// Whether it finds notes.
    finds_notes: bool,
}

/// What one listener serves: the router over the use cases, with its own shutdown.
struct Listening {
    app: Arc<UseCases>,
    search: Arc<SearchItems>,
    notifier: Arc<BroadcastNotifier>,
    versions: ClientVersions,
    code: CodeGraphs,
    knowledge: KnowledgeSearch,
    fakes: Fakes,
    traffic: Arc<Traffic>,
}

impl Listening {
    /// Serves on `listener` until the shutdown it answers is stopped.
    fn serve(self, listener: tokio::net::TcpListener) -> Arc<Shutdown> {
        let shutdown = Arc::new(Shutdown::new());
        let live = LiveDocuments::new(self.app.clone(), shutdown.signal(), LiveOptions::default());
        tokio::spawn(live.clone().watch(self.notifier.subscribe()));
        let streams = EventStreams::new(
            self.notifier,
            shutdown.signal(),
            StreamOptions {
                heartbeat: StdDuration::from_secs(1),
                ..StreamOptions::default()
            },
        );
        let options = HttpOptions {
            clock: self.fakes.clock.clone(),
            tokens: self.fakes.tokens.clone(),
            versions: self.versions,
            new_projects: NewProjects::Admins,
            code: self.code,
            knowledge: self.knowledge,
            trial_knowledge: true,
            live: Some(live),
            ..HttpOptions::default()
        };
        let service = router(self.app, self.search, streams, options)
            .layer(middleware::from_fn_with_state(self.traffic, record))
            .into_make_service_with_connect_info::<SocketAddr>();
        let mut stop = shutdown.signal();
        tokio::spawn(async move {
            let _ = axum::serve(listener, service)
                .with_graceful_shutdown(async move { stop.stopped().await })
                .await;
        });
        shutdown
    }
}

impl TestServer {
    /// Starts a server on an ephemeral port with an empty database.
    ///
    /// # Errors
    /// When the runtime, the database or the port cannot be set up.
    pub fn start() -> Setup<Self> {
        Self::serving(Setting::default())
    }

    /// Starts a server, as [`start`](Self::start) does, whose members can be told through Slack,
    /// Telegram and mail: each channel is pointed at a stand-in on the loopback address, every
    /// notice links below [`PUBLIC_URL`], and the bot is [`BOT_NAME`]. Nothing is sent on a
    /// schedule: [`tick_notifications`](Self::tick_notifications),
    /// [`send_notifications`](Self::send_notifications) and
    /// [`take_channel_links`](Self::take_channel_links) each run one pass.
    ///
    /// # Errors
    /// When a stand-in, the runtime, the database or the port cannot be set up.
    pub fn with_channels() -> Setup<Self> {
        Self::serving(Setting {
            endpoints: Some(Endpoints::start()?),
            ..Setting::default()
        })
    }

    /// Starts a server, as [`start`](Self::start) does, that keeps the graphs of code its members
    /// publish, in a file beside its database. It sweeps them on no schedule.
    ///
    /// # Errors
    /// When the runtime, one of the files or the port cannot be set up.
    pub fn with_code_graphs() -> Setup<Self> {
        Self::serving(Setting {
            keeps_graphs: true,
            ..Setting::default()
        })
    }

    /// Starts a server, as [`start`](Self::start) does, that finds the notes of a project by their words,
    /// those that [`index_notes`](Self::index_notes) has seen.
    ///
    /// # Errors
    /// When the runtime, one of the files or the port cannot be set up.
    pub fn finding_notes() -> Setup<Self> {
        Self::serving(Setting {
            finds_notes: true,
            ..Setting::default()
        })
    }

    /// Brings the index of the notes up to what they say now.
    ///
    /// # Errors
    /// When the server was not started to [find notes](Self::finding_notes), or the index cannot be used.
    pub fn index_notes(&self) -> Setup<()> {
        let KnowledgeSearch::On(knowledge) = &self.knowledge else {
            return Err(SetupError("this server finds no notes".to_owned()));
        };
        let mut indexing = knowledge.indexing();
        self.runtime.block_on(async {
            indexing.look().await.map_err(failed("the index"))?;
            while let Some(portion) = indexing.read_next().await {
                portion.notes.map_err(failed("the index of a project"))?;
            }
            Ok(())
        })
    }

    /// Starts a server that serves `yw` clients from `min` on and recommends `latest`, each a
    /// release version such as `0.4.0`; `None` leaves it unset.
    ///
    /// # Errors
    /// When a version does not parse, `latest` is older than `min`, or the server cannot start.
    pub fn with_client_versions(min: Option<&str>, latest: Option<&str>) -> Setup<Self> {
        let parse = |text: Option<&str>| {
            text.map(semver::Version::parse)
                .transpose()
                .map_err(failed("a client version"))
        };
        let versions = ClientVersions::new(parse(min)?, parse(latest)?)
            .map_err(failed("the client versions"))?;
        Self::serving(Setting {
            versions,
            ..Setting::default()
        })
    }

    /// Starts a server, as [`start`](Self::start) does, that keeps its members' tracker tokens,
    /// encrypted under a key of its own, and checks each with a stand-in for GitHub that refuses
    /// every token until [`accept_tracker_token`](Self::accept_tracker_token) names it.
    ///
    /// # Errors
    /// When the runtime, the database or the port cannot be set up.
    pub fn with_tracker() -> Setup<Self> {
        Self::serving(Setting {
            verifier: Some(Arc::new(ScriptedVerifier::default())),
            ..Setting::default()
        })
    }

    /// Has the stand-in for GitHub accept `token` as signing in as `login` with these `scopes`
    /// (`None`: it reports none, as for a fine-grained token).
    ///
    /// # Errors
    /// When the server was not started [with a tracker](Self::with_tracker).
    pub fn accept_tracker_token(
        &self,
        token: &str,
        login: &str,
        scopes: Option<&[&str]>,
    ) -> Setup<()> {
        let verifier = self
            .verifier
            .as_ref()
            .ok_or_else(|| SetupError("this server keeps no tracker tokens".to_owned()))?;
        verifier.accepts(token, login, scopes);
        Ok(())
    }

    /// Has the stand-in for GitHub's writes and boards take `token` as signing in as `login`; it
    /// refuses every token it was not told about.
    pub fn tracker_signs_in(&self, token: &str, login: &str) {
        self.fakes.tracker.signs_in(token, login);
    }

    fn serving(setting: Setting) -> Setup<Self> {
        let Setting {
            versions,
            endpoints,
            verifier,
            keeps_graphs,
            finds_notes,
        } = setting;
        let config = endpoints.as_ref().map(Endpoints::config).transpose()?;
        let tracker_tokens = match &verifier {
            Some(verifier) => TrackerTokens::On(TokenTools {
                sealer: Arc::new(XChaChaSealer::new(
                    TokenKey::from_bytes(&[42; 32]).map_err(failed("the token key"))?,
                    Arc::new(OsNonces),
                )),
                verifier: verifier.clone(),
            }),
            None => TrackerTokens::Off(TrackerOff::NoKey),
        };
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .map_err(failed("a runtime for the test server"))?;
        let dir = tempfile::tempdir().map_err(failed("a directory for the database"))?;
        let fakes = Fakes::new(START);
        let path = dir.path().join("yw.db");
        let graphs = dir.path().join("code.db");
        let notes = dir.path().join("notes.db");
        let traffic = Arc::new(Traffic::default());
        let logged = traffic.clone();
        let (app, search, notifier, code, knowledge, shutdown, address) =
            runtime.block_on(async {
                let result: Setup<_> = async {
                    let store = Arc::new(
                        SqliteStore::open(&path)
                            .await
                            .map_err(failed("the database opens"))?,
                    );
                    let notifier = Arc::new(BroadcastNotifier::new(64));
                    let notify = notify_parts(config.as_ref())
                        .map_err(failed("the notification channels"))?;
                    let search = Arc::new(SearchItems::new(store.clone(), Meaning::Off));
                    let deps = Dependencies {
                        similarity: Arc::new(StoredSimilarity::new(store.clone(), Meaning::Off)),
                        store,
                        notifier: notifier.clone(),
                        channels: notify.channels,
                        link_inbox: notify.link_inbox,
                        mailer: notify.mailer,
                        public_url: notify.public_url,
                        tracker_tokens,
                        joint_texts: Arc::new(YjsTexts),
                        ..fakes.dependencies()
                    };
                    let app = Arc::new(UseCases::new(&deps));
                    let code = if keeps_graphs {
                        CodeGraphs::open(&deps, &graphs, GraphLimits::default(), Meaning::Off)
                    } else {
                        CodeGraphs::Off
                    };
                    if matches!(code, CodeGraphs::Unusable) {
                        return Err(SetupError("the file of the code graphs opens".to_owned()));
                    }
                    let knowledge = if finds_notes {
                        KnowledgeSearch::open(&deps, &notes, Arc::new(NotesModel::of(None)))
                    } else {
                        KnowledgeSearch::Off
                    };
                    if matches!(knowledge, KnowledgeSearch::Unusable) {
                        return Err(SetupError("the index of the notes opens".to_owned()));
                    }
                    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
                        .await
                        .map_err(failed("an ephemeral port"))?;
                    let address = listener.local_addr().map_err(failed("the bound address"))?;
                    let shutdown = Listening {
                        app: app.clone(),
                        search: search.clone(),
                        notifier: notifier.clone(),
                        versions: versions.clone(),
                        code: code.clone(),
                        knowledge: knowledge.clone(),
                        fakes: fakes.clone(),
                        traffic: logged,
                    }
                    .serve(listener);
                    Ok((app, search, notifier, code, knowledge, shutdown, address))
                }
                .await;
                result
            })?;
        Ok(Self {
            runtime,
            fakes,
            app,
            search,
            notifier,
            versions,
            code,
            knowledge,
            shutdown: Mutex::new(shutdown),
            address,
            traffic,
            endpoints,
            verifier,
            _dir: dir,
        })
    }

    /// Runs one pass of the sweep that decides which notifications are due and which are
    /// withdrawn.
    ///
    /// # Errors
    /// When the pass fails.
    pub fn tick_notifications(&self) -> Setup<NotifySweep> {
        self.runtime
            .block_on(self.app.tick_notifications.execute())
            .map_err(failed("the notification sweep"))
    }

    /// Runs one pass of the sender, which sends the notifications that are due.
    ///
    /// # Errors
    /// When the pass fails.
    pub fn send_notifications(&self) -> Setup<SendReport> {
        self.runtime
            .block_on(self.app.send_notifications.execute())
            .map_err(failed("the notification sender"))
    }

    /// Reads the Telegram bot's messages once, linking the chats that sent a valid code.
    ///
    /// # Errors
    /// When the pass fails.
    pub fn take_channel_links(&self) -> Setup<LinkReport> {
        self.runtime
            .block_on(self.app.take_channel_links.execute())
            .map_err(failed("reading the bot's messages"))
    }

    /// Queues the answer of the stand-in for Telegram to its next call: the bot received `text`
    /// from the private chat `chat`, sent at the server's present time.
    /// [`take_channel_links`](Self::take_channel_links) reads it, while some member's link waits
    /// for its code.
    ///
    /// # Errors
    /// When the server was not started [with channels](Self::with_channels).
    pub fn telegram_receives(&self, chat: i64, text: &str) -> Setup<()> {
        let endpoints = self.endpoints()?;
        let update_id = endpoints.next_update.fetch_add(1, Ordering::SeqCst);
        let body = serde_json::json!({
            "ok": true,
            "result": [{
                "update_id": update_id,
                "message": {
                    "chat": {"id": chat, "type": "private"},
                    "date": self.fakes.clock.now().unix_timestamp(),
                    "text": text,
                },
            }],
        });
        endpoints
            .telegram
            .then_answer(HttpAnswer::new(200, &body.to_string()));
        Ok(())
    }

    /// The texts the Telegram bot sent, as (chat, text), oldest first: linking replies and
    /// notices alike. Empty for a server without channels.
    pub fn telegram_sent(&self) -> Vec<(i64, String)> {
        self.endpoints
            .iter()
            .flat_map(|endpoints| endpoints.telegram.requests())
            .filter(|request| request.path.ends_with("/sendMessage"))
            .filter_map(|request| {
                let body = json_body(&request);
                Some((body["chat_id"].as_i64()?, body["text"].as_str()?.to_owned()))
            })
            .collect()
    }

    /// The direct messages the Slack bot posted, as (member id, text), oldest first: codes and
    /// notices alike. Empty for a server without channels.
    pub fn slack_sent(&self) -> Vec<(String, String)> {
        self.endpoints
            .iter()
            .flat_map(|endpoints| endpoints.slack.requests())
            .filter_map(|request| {
                let body = json_body(&request);
                Some((
                    body["channel"].as_str()?.to_owned(),
                    body["text"].as_str()?.to_owned(),
                ))
            })
            .collect()
    }

    /// The mails the mail server received, oldest first. Empty for a server without channels.
    pub fn mails(&self) -> Vec<Mail> {
        self.endpoints
            .iter()
            .flat_map(|endpoints| endpoints.smtp.mails())
            .collect()
    }

    fn endpoints(&self) -> Setup<&Endpoints> {
        self.endpoints
            .as_ref()
            .ok_or_else(|| SetupError("the server was started without channels".to_owned()))
    }

    /// How many requests the server has received.
    pub fn requests(&self) -> usize {
        self.traffic.paths().len()
    }

    /// How many requests the server has received for this path (`/v1/heartbeat`).
    pub fn requests_to(&self, path: &str) -> usize {
        self.traffic
            .paths()
            .iter()
            .filter(|seen| *seen == path)
            .count()
    }

    /// The paths of every request received, oldest first.
    pub fn request_paths(&self) -> Vec<String> {
        self.traffic.paths().clone()
    }

    /// Every request received as text, oldest first: its method, path and query, its headers and
    /// its body.
    pub fn request_log(&self) -> Vec<String> {
        self.traffic.whole().clone()
    }

    /// Holds back every answer from now on by `delay`; zero answers at once again.
    pub fn delay_answers(&self, delay: StdDuration) {
        let millis = u64::try_from(delay.as_millis()).unwrap_or(u64::MAX);
        self.traffic.delay_ms.store(millis, Ordering::SeqCst);
    }

    /// Returns one temporary failure for the named method and path, without applying the request.
    pub fn refuse_once(&self, method: &str, path: &str) {
        self.fail_once(
            method,
            path,
            Fault::Refused(StatusCode::SERVICE_UNAVAILABLE),
        );
    }

    /// Answers once that the caller asks too often, without applying the request.
    pub fn turn_away_once(&self, method: &str, path: &str) {
        self.fail_once(method, path, Fault::Refused(StatusCode::TOO_MANY_REQUESTS));
    }

    /// Applies the named request once but replaces its successful answer with a temporary error.
    pub fn refuse_response_once(&self, method: &str, path: &str) {
        self.fail_once(method, path, Fault::AnswerLost);
    }

    /// Applies the named request once and breaks its connection off in the middle of the answer.
    pub fn break_off_once(&self, method: &str, path: &str) {
        self.fail_once(method, path, Fault::BrokenOff);
    }

    /// Does this once the named request was served, before its answer goes out: whoever asked reads
    /// what was so before it.
    pub fn meanwhile(&self, method: &str, path: &str, act: impl FnOnce() + Send + 'static) {
        self.traffic
            .meanwhile
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(Meanwhile {
                method: method.to_owned(),
                path: path.to_owned(),
                act: Box::new(act),
            });
    }

    /// Answers once as a server without this route, without applying the request.
    pub fn omit_route_once(&self, method: &str, path: &str) {
        self.fail_once(method, path, Fault::Refused(StatusCode::NOT_FOUND));
    }

    /// Answers once that there is no room for work on graphs of code, without applying the request.
    pub fn be_busy_once(&self, method: &str, path: &str) {
        self.fail_once(method, path, Fault::Busy);
    }

    fn fail_once(&self, method: &str, path: &str, fault: Fault) {
        self.traffic
            .failing
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(Failing {
                method: method.to_owned(),
                path: path.to_owned(),
                fault,
            });
    }

    /// Stops serving: from now on the server cannot be reached, its event streams closed.
    pub fn stop(&self) {
        self.current_shutdown().stop();
    }

    /// Serves again on the same address and database after [`stop`](Self::stop), as a server
    /// that was restarted: what happened meanwhile is in its log.
    ///
    /// # Errors
    /// When the address cannot be bound again within ten seconds.
    pub fn start_again(&self) -> Setup<()> {
        let listener = self.runtime.block_on(async {
            let deadline = tokio::time::Instant::now() + StdDuration::from_secs(10);
            loop {
                match tokio::net::TcpListener::bind(self.address).await {
                    Ok(listener) => return Ok(listener),
                    Err(error) if tokio::time::Instant::now() >= deadline => {
                        return Err(failed("the same address again")(error));
                    }
                    Err(_) => tokio::time::sleep(StdDuration::from_millis(50)).await,
                }
            }
        })?;
        let _entered = self.runtime.enter();
        let shutdown = Listening {
            app: self.app.clone(),
            search: self.search.clone(),
            notifier: self.notifier.clone(),
            versions: self.versions.clone(),
            code: self.code.clone(),
            knowledge: self.knowledge.clone(),
            fakes: self.fakes.clone(),
            traffic: self.traffic.clone(),
        }
        .serve(listener);
        *self
            .shutdown
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = shutdown;
        Ok(())
    }

    /// Starts a conversation from `from` to the member `to`, through the use cases rather than a
    /// route, so it is written while the server is stopped too, and answers its message's id.
    ///
    /// # Errors
    /// When a value is malformed or the message is refused.
    pub fn message(
        &self,
        from: &Person,
        to: &str,
        subject: &str,
        body: &str,
        importance: Importance,
    ) -> Setup<u64> {
        let started = self
            .runtime
            .block_on(self.app.start_thread.execute(
                &from.actor,
                StartThreadInput {
                    subject: Subject::parse(subject).map_err(failed("a subject"))?,
                    to: Addressees::Members(vec![Handle::parse(to).map_err(failed("a handle"))?]),
                    item: None,
                    label: SessionLabel::parse("web").map_err(failed("a label"))?,
                    body: Body::parse(body).map_err(failed("a body"))?,
                    importance,
                    ack_required: false,
                },
            ))
            .map_err(failed("the message is posted"))?;
        Ok(started.message.record.id.0)
    }

    fn current_shutdown(&self) -> Arc<Shutdown> {
        self.shutdown
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// The server's base URL, `http://127.0.0.1:<port>`.
    pub fn url(&self) -> String {
        format!("http://{}", self.address)
    }

    /// A new project with its admin.
    ///
    /// # Errors
    /// When the slug or handle is invalid or taken.
    pub fn project(&self, slug: &str, admin: &str) -> Setup<Person> {
        let created = self
            .runtime
            .block_on(self.app.init_project.execute(InitProjectInput {
                slug: ProjectSlug::parse(slug).map_err(failed("a project slug"))?,
                admin: new_member(admin)?,
            }))
            .map_err(failed("the project is created"))?;
        self.sign_in(admin, created.token.expose())
    }

    /// A new member of the admin's project.
    ///
    /// # Errors
    /// When the handle is invalid or taken.
    pub fn member(&self, admin: &Person, handle: &str, role: Role) -> Setup<Person> {
        let created = self
            .runtime
            .block_on(self.app.create_member.execute(
                &admin.actor,
                CreateMemberInput {
                    member: new_member(handle)?,
                    role,
                },
            ))
            .map_err(failed("the member is created"))?;
        self.sign_in(handle, created.token.expose())
    }

    /// Applies a settings document written as JSON.
    ///
    /// # Errors
    /// When the document is refused.
    pub fn settings(&self, admin: &Person, document: Value) -> Setup<()> {
        let document: SettingsDocument =
            serde_json::from_value(document).map_err(failed("a settings document"))?;
        self.runtime
            .block_on(self.app.apply_settings.execute(&admin.actor, document))
            .map_err(failed("the settings are applied"))?;
        Ok(())
    }

    /// Reports a pull request merge as an authorized importer.
    ///
    /// # Errors
    /// When the pull request reference is invalid or the report is refused.
    pub fn report_merge(
        &self,
        importer: &Person,
        pr: &str,
        base: &str,
        merged_at: OffsetDateTime,
    ) -> Setup<()> {
        let report = PrReport {
            pr: PrRef::parse(pr).map_err(failed("a pull request reference"))?,
            end: ReportedEnd::Merged {
                base: base.to_owned(),
                merged_at,
                files: None,
                head: None,
            },
        };
        self.runtime
            .block_on(self.app.report_pr.execute(&importer.actor, report))
            .map_err(failed("the merge is reported"))?;
        Ok(())
    }

    /// The latest report the server keeps of the run `key`, which works on `item`, as `who` may
    /// read it.
    ///
    /// # Errors
    /// When nothing was reported of the run, or it cannot be read.
    pub fn reported_run(&self, who: &Person, item: u64, key: &str) -> Setup<RunReport> {
        let items = BTreeSet::from([ItemId(item)]);
        self.runtime
            .block_on(self.app.reported_runs.on_items(&who.actor, &items))
            .map_err(failed("the runs are read"))?
            .into_iter()
            .map(|named| named.run)
            .find(|kept| kept.run.as_str() == key)
            .map(|kept| kept.report)
            .ok_or_else(|| SetupError(format!("nothing was reported of run {key}")))
    }

    /// What the server keeps of what `who`'s run `key` did, its helpers' steps left out.
    ///
    /// # Errors
    /// When nobody reported such a run, or the store fails.
    pub fn run_steps(&self, who: &Person, key: &str) -> Setup<Vec<RunStep>> {
        let key = RunKey::parse(key).map_err(failed("the run is named"))?;
        let mut steps: Vec<RunStep> = Vec::new();
        loop {
            let after = StepPage::After(steps.last().map_or(0, |step| step.seq));
            let page = self
                .runtime
                .block_on(self.app.run_steps.read(
                    &who.actor,
                    key.clone(),
                    &StepsOf::Agent,
                    None,
                    after,
                ))
                .map_err(failed("the steps are read"))?
                .steps;
            if page.is_empty() {
                return Ok(steps);
            }
            steps.extend(page);
        }
    }

    /// What the server keeps of what `who`'s run `key` changed.
    ///
    /// # Errors
    /// When nobody reported such a run, or the store fails.
    pub fn run_changes(&self, who: &Person, key: &str) -> Setup<Option<RunChanges>> {
        let key = RunKey::parse(key).map_err(failed("the run is named"))?;
        self.runtime
            .block_on(self.app.run_changes.read(&who.actor, key))
            .map_err(failed("the changes are read"))
    }

    /// What the server keeps of the picture `sha256` of `who`'s run `key`.
    ///
    /// # Errors
    /// When the key is malformed, or the server has no such picture for them.
    pub fn run_picture(&self, who: &Person, key: &str, sha256: &PictureDigest) -> Setup<Vec<u8>> {
        let key = RunKey::parse(key).map_err(failed("the run is named"))?;
        self.runtime
            .block_on(self.app.run_pictures.read(&who.actor, &key, sha256))
            .map_err(failed("the picture is read"))
    }

    /// Asks, as `who` does in the browser, for a run of `item` over `areas` in their checkout
    /// `listener`, which listens. Answers the order's id.
    ///
    /// # Errors
    /// When the checkout is malformed, the item cannot be read, or the order is refused.
    pub fn ask_to_start(
        &self,
        who: &Person,
        item: u64,
        areas: &[&str],
        listener: &str,
    ) -> Setup<u64> {
        let asked = ItemContextInput {
            item: ItemId(item),
            notes_budget: 0,
        };
        let read = self
            .runtime
            .block_on(self.app.item_context.execute(&who.actor, asked))
            .map_err(failed("the item is read"))?;
        let ask = RunOrderAsk::Start {
            seen: read.digest().map_err(failed("the item is read"))?,
            item: ItemId(item),
            areas: areas.iter().map(|area| (*area).to_owned()).collect(),
            listener: CheckoutToken::parse(listener).map_err(failed("the checkout is named"))?,
            base: None,
            profile: None,
            pipeline: None,
            from: None,
            branch: None,
            opens: None,
        };
        self.runtime
            .block_on(self.app.run_orders.place(&who.actor, ask))
            .map(|placed| placed.order.id.0)
            .map_err(failed("the run is asked for"))
    }

    /// Attaches a file to the item, under any name the service takes, and answers its id.
    ///
    /// # Errors
    /// When the name is malformed, or the file is refused or not stored.
    pub fn attach_as(&self, who: &Person, item: u64, name: &str, content: &[u8]) -> Setup<u64> {
        // Each file goes under a key of its own.
        static SENT: AtomicU8 = AtomicU8::new(0);
        let key = SendingKey::from_bytes([SENT.fetch_add(1, Ordering::SeqCst); 32]);
        let input = AttachFileInput {
            item: ItemId(item),
            name: FileName::parse(name).map_err(failed("the file is named"))?,
            key,
            draft: false,
        };
        let attach = &self.app.attach_file;
        self.runtime
            .block_on(attach.execute(&who.actor, input, content.to_vec()))
            .map(|made| made.file.file.id.0)
            .map_err(failed("the file is attached"))
    }

    /// Reports, as the integration `importer`, that the branch `branch` of the claim on `item`
    /// changes `paths` of `repo` against `main`, from the merge base `base` committed when the
    /// server's clock started.
    ///
    /// # Errors
    /// When a value is malformed, or the report is refused or not stored.
    pub fn footprint(
        &self,
        importer: &Person,
        item: u64,
        repo: &str,
        branch: &str,
        base: &str,
        paths: &[&str],
    ) -> Setup<()> {
        let input = FootprintInput {
            item: ItemId(item),
            repo: repo.to_owned(),
            branch: BranchName::parse(branch).map_err(failed("a branch"))?,
            base: FootprintBase {
                branch: BranchName::parse("main").map_err(failed("a base branch"))?,
                sha: CommitSha::parse(base).map_err(failed("a commit"))?,
                at: START,
            },
            paths: paths
                .iter()
                .map(|path| RelPath::parse(path).map_err(failed("a path")))
                .collect::<Setup<_>>()?,
            truncated: false,
        };
        let recorded = self
            .runtime
            .block_on(self.app.record_footprint.execute(&importer.actor, input))
            .map_err(failed("the footprint is recorded"))?;
        match recorded {
            FootprintRecorded::Stored { .. } => Ok(()),
            FootprintRecorded::NotStored(why) => Err(SetupError(format!(
                "the footprint is not stored: {}",
                why.code()
            ))),
        }
    }

    /// Claims the item `item` for `who`, from their session `session` — one the command line
    /// does not act as, such as the session an agent host's hooks registered — declaring
    /// `areas`, written as a person names them.
    ///
    /// # Errors
    /// When the claim is refused.
    pub fn claim(&self, who: &Person, item: u64, session: u64, areas: &[&str]) -> Setup<()> {
        self.runtime
            .block_on(self.app.claim_item.execute(
                &who.actor,
                ClaimItemInput {
                    item: ItemId(item),
                    session: SessionId(session),
                    areas: areas.iter().map(|area| (*area).to_owned()).collect(),
                    wide: None,
                    kind: None,
                    branches: Default::default(),
                },
            ))
            .map_err(failed("the item is claimed"))?;
        Ok(())
    }

    /// Moves the server's clock forward.
    pub fn advance(&self, by: Duration) {
        self.fakes.clock.advance(by);
    }

    fn sign_in(&self, handle: &str, token: &str) -> Setup<Person> {
        let actor = self
            .runtime
            .block_on(self.app.authenticate.execute(token))
            .map_err(failed("the token signs in"))?;
        Ok(Person {
            handle: handle.to_owned(),
            token: token.to_owned(),
            actor,
        })
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        self.current_shutdown().stop();
    }
}

fn new_member(handle: &str) -> Setup<NewMember> {
    Ok(NewMember {
        handle: Handle::parse(handle).map_err(failed("a handle"))?,
        display_name: DisplayName::parse(handle).map_err(failed("a display name"))?,
        external_login: None,
    })
}

/// Settings with two repositories: `api` (`https://github.com/acme/api.git`) with the areas
/// `billing` and `search` and a shared lock file, and `web` (`git@github.com:acme/web.git`) with
/// `checkout`.
pub fn two_repositories() -> Value {
    serde_json::json!({
        "stale_after": "1h",
        "repos": [
            {
                "id": "api",
                "remote": "https://github.com/acme/api.git",
                "areas": [
                    {"name": "billing", "paths": ["src/billing/**"]},
                    {"name": "search", "paths": ["src/search/**"]}
                ],
                "hot": [{"paths": ["Cargo.lock"], "kind": "warn-shared", "note": "merge with care"}]
            },
            {
                "id": "web",
                "remote": "git@github.com:acme/web.git",
                "areas": [{"name": "checkout", "paths": ["app/checkout/**"]}]
            }
        ]
    })
}

/// A server that answers every request with one fixed response, as a proxy or a challenge page in
/// front of the real one would. Answers its base URL; it serves until the process ends.
///
/// # Errors
/// When no port can be bound.
pub fn fixed_answer(status: u16, content_type: &str, body: &str) -> Setup<String> {
    let listener = TcpListener::bind("127.0.0.1:0").map_err(failed("an ephemeral port"))?;
    let address = listener.local_addr().map_err(failed("the bound address"))?;
    let response = format!(
        "HTTP/1.1 {status} Fixed\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut request = [0_u8; 8192];
            let _ = stream.read(&mut request);
            let _ = stream.write_all(response.as_bytes());
        }
    });
    Ok(format!("http://{address}"))
}

/// A server that accepts connections and never answers. Answers its base URL; it listens until
/// the process ends.
///
/// # Errors
/// When no port can be bound.
pub fn silent() -> Setup<String> {
    let listener = TcpListener::bind("127.0.0.1:0").map_err(failed("an ephemeral port"))?;
    let address = listener.local_addr().map_err(failed("the bound address"))?;
    std::thread::spawn(move || {
        let mut open = Vec::new();
        for stream in listener.incoming() {
            open.extend(stream.ok());
        }
    });
    Ok(format!("http://{address}"))
}

/// A base URL nothing listens on.
///
/// # Errors
/// When no port can be bound.
pub fn unreachable() -> Setup<String> {
    let listener = TcpListener::bind("127.0.0.1:0").map_err(failed("an ephemeral port"))?;
    let address = listener.local_addr().map_err(failed("the bound address"))?;
    drop(listener);
    Ok(format!("http://{address}"))
}

/// A server in front of `target` (a base URL such as [`TestServer::url`] answers) that resets the
/// first connection it accepts once the request starts to arrive, and passes every later one
/// through unchanged. Answers its base URL; it listens until the process ends.
///
/// # Errors
/// When no port can be bound, or `target` is no `http://<address>` URL.
pub fn resetting_first_connection(target: &str) -> Setup<String> {
    let upstream = address_of(target)?;
    let listener = TcpListener::bind("127.0.0.1:0").map_err(failed("an ephemeral port"))?;
    let address = listener.local_addr().map_err(failed("the bound address"))?;
    std::thread::spawn(move || {
        let mut incoming = listener.incoming();
        if let Some(Ok(mut first)) = incoming.next() {
            // Closing a socket with unread bytes in its buffer resets the connection.
            let mut started = [0_u8; 1];
            let _ = first.read(&mut started);
            drop(first);
        }
        for stream in incoming {
            let Ok(client) = stream else { continue };
            std::thread::spawn(move || pass_through(client, upstream));
        }
    });
    Ok(format!("http://{address}"))
}

/// A server in front of `target` that passes the first request it gets on and, once the answer starts to
/// arrive, resets the connection in place of passing that back. Every later connection it passes through
/// unchanged. Answers its base URL; it listens until the process ends.
///
/// # Errors
/// When no port can be bound, or `target` is no `http://<address>` URL.
pub fn losing_first_answer(target: &str) -> Setup<String> {
    let upstream = address_of(target)?;
    let listener = TcpListener::bind("127.0.0.1:0").map_err(failed("an ephemeral port"))?;
    let address = listener.local_addr().map_err(failed("the bound address"))?;
    std::thread::spawn(move || {
        let mut incoming = listener.incoming();
        if let Some(Ok(first)) = incoming.next() {
            let _ = lose_the_answer(&first, upstream);
        }
        for client in incoming.flatten() {
            std::thread::spawn(move || pass_through(client, upstream));
        }
    });
    Ok(format!("http://{address}"))
}

/// Passes the request of `client` on and waits for its answer. The request is looked at and never taken
/// out of the socket's buffer, so that closing the socket resets the connection.
fn lose_the_answer(client: &std::net::TcpStream, upstream: SocketAddr) -> io::Result<()> {
    let mut request = vec![0_u8; 64 * 1024];
    let mut came = 0;
    while !is_whole(request.get(..came).unwrap_or_default()) {
        std::thread::sleep(StdDuration::from_millis(5));
        came = client.peek(&mut request)?;
    }
    let mut server = std::net::TcpStream::connect(upstream)?;
    server.write_all(request.get(..came).unwrap_or_default())?;
    server.read_exact(&mut [0_u8; 1])
}

/// Whether these bytes are a request with everything its head says is in the body.
fn is_whole(request: &[u8]) -> bool {
    let request = String::from_utf8_lossy(request);
    let Some((head, body)) = request.split_once("\r\n\r\n") else {
        return false;
    };
    let length = head.lines().find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.eq_ignore_ascii_case("content-length")
            .then(|| value.trim().parse().ok())?
    });
    body.len() >= length.unwrap_or(0)
}

fn address_of(target: &str) -> Setup<SocketAddr> {
    target
        .strip_prefix("http://")
        .and_then(|address| address.parse().ok())
        .ok_or_else(|| SetupError(format!("{target} is not http://<address>")))
}

/// Copies the bytes of `client` to `upstream` and back until either side closes.
fn pass_through(client: std::net::TcpStream, upstream: SocketAddr) {
    let Ok(server) = std::net::TcpStream::connect(upstream) else {
        return;
    };
    let (Ok(mut client_in), Ok(mut server_out)) = (client.try_clone(), server.try_clone()) else {
        return;
    };
    let forward = std::thread::spawn(move || {
        let _ = std::io::copy(&mut client_in, &mut server_out);
        let _ = server_out.shutdown(std::net::Shutdown::Write);
    });
    let (mut server_in, mut client_out) = (server, client);
    let _ = std::io::copy(&mut server_in, &mut client_out);
    let _ = client_out.shutdown(std::net::Shutdown::Write);
    let _ = forward.join();
}

/// A server in front of `target` that opens no connection for `hold`: its queue of connections
/// waiting to be accepted is kept full, so a client's connection stays unopened and its connect
/// limit runs out, where the system drops a connection to a full queue rather than refusing it, as
/// Linux does. After `hold` it passes every connection through to `target`. Answers its base
/// URL; it listens until the process ends.
///
/// # Errors
/// When no port can be bound, the queue cannot be filled, or `target` is no `http://<address>`
/// URL.
pub fn unopened_for(target: &str, hold: StdDuration) -> Setup<String> {
    let upstream: SocketAddr = target
        .strip_prefix("http://")
        .and_then(|address| address.parse().ok())
        .ok_or_else(|| SetupError(format!("{target} is not http://<address>")))?;
    let (ready, address) = std::sync::mpsc::channel::<Setup<SocketAddr>>();
    std::thread::spawn(move || {
        let runtime = match tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            Ok(runtime) => runtime,
            Err(error) => {
                let _ = ready.send(Err(failed("a runtime")(error)));
                return;
            }
        };
        runtime.block_on(async move {
            let listening = async {
                let socket = tokio::net::TcpSocket::new_v4().map_err(failed("a socket"))?;
                let local: SocketAddr = ([127, 0, 0, 1], 0).into();
                socket.bind(local).map_err(failed("an ephemeral port"))?;
                let listener = socket.listen(1).map_err(failed("a listening socket"))?;
                let address = listener.local_addr().map_err(failed("the bound address"))?;
                let mut fillers = Vec::new();
                loop {
                    let connect = tokio::net::TcpStream::connect(address);
                    match tokio::time::timeout(StdDuration::from_millis(300), connect).await {
                        Ok(Ok(stream)) if fillers.len() < 64 => fillers.push(stream),
                        Ok(_) => {
                            return Err(SetupError(
                                "a full queue refuses connections here instead of keeping them unopened"
                                    .to_owned(),
                            ));
                        }
                        Err(_) => break,
                    }
                }
                Ok((listener, address, fillers))
            };
            let (listener, address, fillers) = match listening.await {
                Ok(listening) => listening,
                Err(error) => {
                    let _ = ready.send(Err(error));
                    return;
                }
            };
            let _ = ready.send(Ok(address));
            tokio::time::sleep(hold).await;
            drop(fillers);
            while let Ok((stream, _)) = listener.accept().await {
                let Ok(client) = stream.into_std() else { continue };
                if client.set_nonblocking(false).is_ok() {
                    std::thread::spawn(move || pass_through(client, upstream));
                }
            }
        });
    });
    let address = address.recv().map_err(failed("the listening address"))??;
    Ok(format!("http://{address}"))
}
