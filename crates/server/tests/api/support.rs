//! The real router over the SQLite store on a temporary file. The clock, ids and secrets are the
//! fakes, so a test can move time; everything else is the production wiring, the notifier that
//! wakes the event streams and the composition of the outside channels included.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{HeaderMap, Method, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::Value;
use tempfile::TempDir;
use time::OffsetDateTime;
use time::macros::datetime;
use tokio::sync::broadcast;
use tower::ServiceExt;

use yw_app::fakes::{Fakes, ScriptedVerifier};
use yw_app::ports::{
    ItemSimilarity, Meaning, TokenGenerator, TokenTools, TrackerCredentials, TrackerOff,
    TrackerTokens,
};
use yw_app::public_url::PublicUrl;
use yw_app::use_cases::{CreateMemberInput, InitProjectInput, NewMember, UseCases};
use yw_app::{Actor, Dependencies};
use yw_domain::handle::Handle;
use yw_domain::item::AttachedFile;
use yw_domain::member::{DisplayName, Role};
use yw_domain::project::ProjectSlug;
use yw_domain::settings::SettingsDocument;
use yw_fake_endpoints::{FakeGitHub, FakeHttp, FakeSmtp, HttpAnswer};
use yw_notify::{Secret, SmtpSecurity, SmtpSettings};
use yw_search::{Indexer, SearchItems, StoredSimilarity};
use yw_server::adapters::{BroadcastNotifier, Wakeup};
use yw_server::code_graphs::{CodeGraphs, GraphLimits};
use yw_server::config::{NotifyConfig, SlackConfig, TelegramConfig};
use yw_server::http::{HttpOptions, router};
use yw_server::joint_texts::YjsTexts;
use yw_server::knowledge::{KnowledgeSearch, NotesModel};
use yw_server::live::{LiveDocuments, LiveOptions};
use yw_server::notify::notify_parts;
use yw_server::stream::{EventStreams, Shutdown, StreamOptions};
use yw_store_sqlite::SqliteStore;
use yw_token_cipher::{OsNonces, TokenKey, XChaChaSealer};
use yw_tracker_github::{GitHubSettings, GitHubTracker};

/// When every test starts.
pub const START: OffsetDateTime = datetime!(2026-03-02 09:00:00 UTC);

/// The address requests come from unless a test says otherwise.
pub const PEER: &str = "203.0.113.10:50000";

/// The address every notice of a world with channels links below.
pub const PUBLIC_URL: &str = "https://yw.example.com";

/// The username of the Telegram bot of a world with channels.
pub const BOT_NAME: &str = "acme_yw_bot";

/// Stand-ins for the Slack and Telegram APIs and for a mail server, which a world's channels are
/// pointed at. Slack answers every call with success; Telegram answers every call with success and
/// no update, unless a test queues another answer.
pub struct Endpoints {
    /// Slack's Web API.
    pub slack: FakeHttp,
    /// Telegram's Bot API.
    pub telegram: FakeHttp,
    /// The mail server.
    pub smtp: FakeSmtp,
}

impl Endpoints {
    /// The three endpoints, started.
    pub fn start() -> Self {
        Self {
            slack: FakeHttp::start(HttpAnswer::new(200, r#"{"ok":true}"#)).unwrap(),
            telegram: FakeHttp::start(HttpAnswer::new(200, r#"{"ok":true,"result":[]}"#)).unwrap(),
            smtp: FakeSmtp::start().unwrap(),
        }
    }

    /// The configuration of all three channels, pointed at the endpoints, with [`PUBLIC_URL`].
    pub fn config(&self) -> NotifyConfig {
        NotifyConfig {
            public_url: PublicUrl::parse(PUBLIC_URL).unwrap(),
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
        }
    }

    /// Queues Telegram's answer to the next call: the bot received these texts, each from the
    /// private chat beside it, all sent at `sent_at`.
    pub fn telegram_receives(&self, sent_at: OffsetDateTime, messages: &[(i64, &str)]) {
        let result: Vec<Value> = messages
            .iter()
            .zip(1_i64..)
            .map(|((chat, text), update_id)| {
                serde_json::json!({
                    "update_id": update_id,
                    "message": {
                        "chat": {"id": chat, "type": "private"},
                        "date": sent_at.unix_timestamp(),
                        "text": text,
                    },
                })
            })
            .collect();
        let body = serde_json::json!({"ok": true, "result": result}).to_string();
        self.telegram.then_answer(HttpAnswer::new(200, &body));
    }

    /// The `sendMessage` calls Telegram received, as (chat, text), oldest first.
    pub fn telegram_sent(&self) -> Vec<(i64, String)> {
        self.telegram
            .requests()
            .into_iter()
            .filter(|request| request.path.ends_with("/sendMessage"))
            .map(|request| {
                let body: Value = serde_json::from_str(&request.body_text()).unwrap();
                (
                    body["chat_id"].as_i64().unwrap(),
                    body["text"].as_str().unwrap().to_owned(),
                )
            })
            .collect()
    }

    /// The messages Slack was asked to post, as (channel, text), oldest first.
    pub fn slack_sent(&self) -> Vec<(String, String)> {
        self.slack
            .requests()
            .into_iter()
            .map(|request| {
                let body: Value = serde_json::from_str(&request.body_text()).unwrap();
                (
                    body["channel"].as_str().unwrap().to_owned(),
                    body["text"].as_str().unwrap().to_owned(),
                )
            })
            .collect()
    }
}

/// The confirmation code a text of yw carries: its one word of ten letters and digits of the
/// code's alphabet.
pub fn code_in(text: &str) -> String {
    let codes: Vec<&str> = text
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| {
            word.len() == 10
                && word
                    .bytes()
                    .all(|byte| yw_domain::notify::CODE_ALPHABET.contains(&byte))
        })
        .collect();
    assert_eq!(codes.len(), 1, "{text}");
    codes[0].to_owned()
}

/// One member signed in.
#[derive(Clone)]
pub struct Person {
    /// Their token.
    pub token: String,
    /// What the token authenticates.
    pub actor: Actor,
}

/// A database file, the use cases over it, and the router.
pub struct World {
    /// The fakes behind the clock, ids and secrets.
    pub fakes: Fakes,
    /// The store.
    pub store: Arc<SqliteStore>,
    /// The use cases, for setting up what no route of the router does.
    pub app: Arc<UseCases>,
    /// The router.
    pub router: Router,
    /// Ends the router's event streams.
    pub shutdown: Arc<Shutdown>,
    /// Whether items are matched by meaning, and by which model.
    pub meaning: Meaning,
    /// The tracker tokens the use cases read.
    pub credentials: Arc<dyn TrackerCredentials>,
    /// The graphs of code that the router serves; off unless the world is told to keep them.
    pub graphs: CodeGraphs,
    notifier: Arc<BroadcastNotifier>,
    dir: Arc<TempDir>,
}

/// The tracker tokens of a server that encrypts them under a key of 32 bytes `key` and checks
/// them with `verifier`.
pub fn tracker(key: u8, verifier: &Arc<ScriptedVerifier>) -> TrackerTokens {
    TrackerTokens::On(TokenTools {
        sealer: Arc::new(XChaChaSealer::new(
            TokenKey::from_bytes(&[key; 32]).unwrap(),
            Arc::new(OsNonces),
        )),
        verifier: verifier.clone(),
    })
}

/// An answer: status, headers and JSON body (`Null` when the body is empty).
pub struct Answer {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: Value,
}

impl World {
    /// A world with the default network options.
    pub async fn new() -> Self {
        Self::with_options(HttpOptions::default()).await
    }

    /// A world with these network options.
    pub async fn with_options(options: HttpOptions) -> Self {
        Self::with(options, StreamOptions::default()).await
    }

    /// A world with these network and stream options.
    pub async fn with(options: HttpOptions, stream: StreamOptions) -> Self {
        Self::composed(options, stream, None).await
    }

    /// A world whose items are matched by meaning as `meaning` says.
    pub async fn with_meaning(meaning: Meaning) -> Self {
        Self::built(
            HttpOptions::default(),
            StreamOptions::default(),
            None,
            None,
            meaning,
            TrackerTokens::Off(TrackerOff::NoKey),
        )
        .await
    }

    /// A world whose server keeps members' tracker tokens as `tracker` says.
    pub async fn with_tracker(tracker: TrackerTokens) -> Self {
        Self::built(
            HttpOptions::default(),
            StreamOptions::default(),
            None,
            None,
            Meaning::Off,
            tracker,
        )
        .await
    }

    /// A world whose server keeps members' tracker tokens as `tracker` says and has no connection
    /// to the tracker itself, as a server built before it can write to one.
    pub async fn unconnected(tracker: TrackerTokens) -> Self {
        let mut world = Self::with_tracker(tracker.clone()).await;
        let (app, credentials, router) = world.wiring(&tracker, false).wire();
        world.app = app;
        world.credentials = credentials;
        world.router = router;
        world
    }

    /// A world whose server reaches GitHub at `github`, as the production server does: the
    /// adapter checks stored tokens, writes to the tracker and reads its boards there, and the
    /// tokens are kept under a key of its own.
    pub async fn on_github(github: &FakeGitHub) -> Self {
        Self::on_github_url(&github.url()).await
    }

    pub async fn on_github_url(url: &str) -> Self {
        let mut world = Self::new().await;
        let adapter = Arc::new(
            GitHubTracker::new(GitHubSettings::new(url), world.fakes.clock.clone()).unwrap(),
        );
        let tracker = TrackerTokens::On(TokenTools {
            sealer: Arc::new(XChaChaSealer::new(
                TokenKey::from_bytes(&[3; 32]).unwrap(),
                Arc::new(OsNonces),
            )),
            verifier: adapter.clone(),
        });
        let mut wiring = world.wiring(&tracker, true);
        wiring.github = Some(adapter);
        let (app, credentials, router) = wiring.wire();
        world.app = app;
        world.credentials = credentials;
        world.router = router;
        world
    }

    /// A world whose projects hold at most `limit` bytes of files each.
    pub async fn with_files_limit(limit: u64) -> Self {
        let mut world = Self::new().await;
        let tracker = TrackerTokens::Off(TrackerOff::NoKey);
        let mut wiring = world.wiring(&tracker, true);
        wiring.files_limit = limit;
        let (app, credentials, router) = wiring.wire();
        world.app = app;
        world.credentials = credentials;
        world.router = router;
        world
    }

    /// The same database, clock and ids, wired again with the tracker tokens `tracker` says: a
    /// server restarted with another key, say.
    pub fn rewired(&self, tracker: TrackerTokens) -> Self {
        let (app, credentials, router) = self.wiring(&tracker, true).wire();
        Self {
            fakes: self.fakes.clone(),
            store: self.store.clone(),
            app,
            router,
            shutdown: self.shutdown.clone(),
            meaning: self.meaning.clone(),
            credentials,
            graphs: CodeGraphs::Off,
            notifier: self.notifier.clone(),
            dir: self.dir.clone(),
        }
    }

    /// The same database, clock and ids, served by a server that keeps the graphs of code in the file
    /// `code.db` beside the database: one that was started again, when this one kept them already.
    pub fn keeping_graphs(mut self, limits: GraphLimits) -> Self {
        // The file is kept by one server at a time.
        self.router = Router::new();
        self.graphs = CodeGraphs::Off;
        let deps = Dependencies {
            store: self.store.clone(),
            ..self.fakes.dependencies()
        };
        self.graphs = CodeGraphs::open(&deps, &self.path("code.db"), limits, self.meaning.clone());
        let tracker = TrackerTokens::Off(TrackerOff::NoKey);
        let mut wiring = self.wiring(&tracker, true);
        wiring.options.code = self.graphs.clone();
        let (app, credentials, router) = wiring.wire();
        Self {
            app,
            credentials,
            router,
            ..self
        }
    }

    /// The same database, clock and ids, served by a server that finds notes by the model, with the search.
    pub fn finding_notes(self, model: Arc<NotesModel>) -> (Self, KnowledgeSearch) {
        let deps = Dependencies {
            store: self.store.clone(),
            ..self.fakes.dependencies()
        };
        let search = KnowledgeSearch::open(&deps, &self.path("notes.db"), model);
        let tracker = TrackerTokens::Off(TrackerOff::NoKey);
        let mut wiring = self.wiring(&tracker, true);
        wiring.options.trial_knowledge = true;
        wiring.options.knowledge = search.clone();
        let (app, credentials, router) = wiring.wire();
        let world = Self {
            app,
            credentials,
            router,
            ..self
        };
        (world, search)
    }

    /// The same database, clock and ids, served by a server on which people have documents open.
    pub fn with_live(self, options: LiveOptions) -> (Self, LiveDocuments) {
        let live = LiveDocuments::new(self.app.clone(), self.shutdown.signal(), options);
        tokio::spawn(live.clone().watch(self.wakeups()));
        let options = HttpOptions {
            clock: self.fakes.clock.clone(),
            tokens: self.fakes.tokens.clone(),
            trial_knowledge: true,
            live: Some(live.clone()),
            ..HttpOptions::default()
        };
        let stop = self.shutdown.signal();
        let streams = EventStreams::new(self.notifier.clone(), stop, StreamOptions::default());
        let search = Arc::new(SearchItems::new(self.store.clone(), self.meaning.clone()));
        let router = router(self.app.clone(), search, streams, options);
        (Self { router, ..self }, live)
    }

    /// The wiring of this world's database, clock and ids with the tracker tokens `tracker` says,
    /// connected to the stand-in for the tracker or to none.
    fn wiring<'a>(&'a self, tracker: &'a TrackerTokens, connected: bool) -> Wiring<'a> {
        Wiring {
            fakes: &self.fakes,
            store: &self.store,
            notifier: &self.notifier,
            shutdown: &self.shutdown,
            options: HttpOptions::default(),
            stream: StreamOptions::default(),
            notify: None,
            tokens: self.fakes.tokens.clone(),
            meaning: self.meaning.clone(),
            tracker,
            connected,
            github: None,
            files_limit: AttachedFile::MOST_IN_PROJECT,
        }
    }

    /// A world whose Slack, Telegram and mail channels are the endpoints answered beside it.
    pub async fn with_channels() -> (Self, Endpoints) {
        let endpoints = Endpoints::start();
        let world = Self::with_notify(&endpoints.config()).await;
        (world, endpoints)
    }

    /// A world whose channels are those `config` configures.
    pub async fn with_notify(config: &NotifyConfig) -> Self {
        Self::composed(
            HttpOptions::default(),
            StreamOptions::default(),
            Some(config),
        )
        .await
    }

    /// A world whose secrets, for members and browser sessions alike, come from `tokens`.
    pub async fn with_tokens(tokens: Arc<dyn TokenGenerator>) -> Self {
        Self::built(
            HttpOptions::default(),
            StreamOptions::default(),
            None,
            Some(tokens),
            Meaning::Off,
            TrackerTokens::Off(TrackerOff::NoKey),
        )
        .await
    }

    /// A world with these network and stream options, whose channels are those `notify` configures.
    pub async fn composed(
        options: HttpOptions,
        stream: StreamOptions,
        notify: Option<&NotifyConfig>,
    ) -> Self {
        Self::built(
            options,
            stream,
            notify,
            None,
            Meaning::Off,
            TrackerTokens::Off(TrackerOff::NoKey),
        )
        .await
    }

    async fn built(
        options: HttpOptions,
        stream: StreamOptions,
        notify: Option<&NotifyConfig>,
        tokens: Option<Arc<dyn TokenGenerator>>,
        meaning: Meaning,
        tracker: TrackerTokens,
    ) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let fakes = Fakes::new(START);
        let tokens: Arc<dyn TokenGenerator> = tokens.unwrap_or_else(|| fakes.tokens.clone());
        let store = Arc::new(SqliteStore::open(&dir.path().join("yw.db")).await.unwrap());
        let notifier = Arc::new(BroadcastNotifier::new(64));
        let shutdown = Arc::new(Shutdown::new());
        let (app, credentials, router) = Wiring {
            fakes: &fakes,
            store: &store,
            notifier: &notifier,
            shutdown: &shutdown,
            options,
            stream,
            notify,
            tokens,
            meaning: meaning.clone(),
            tracker: &tracker,
            connected: true,
            github: None,
            files_limit: AttachedFile::MOST_IN_PROJECT,
        }
        .wire();
        Self {
            fakes,
            store,
            app,
            router,
            shutdown,
            meaning,
            credentials,
            graphs: CodeGraphs::Off,
            notifier,
            dir: Arc::new(dir),
        }
    }

    /// A path in the directory of the database, whose file is `yw.db`.
    pub fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    /// What tells of every write from now on.
    pub fn wakeups(&self) -> broadcast::Receiver<Wakeup> {
        self.notifier.subscribe()
    }

    /// Runs one pass of the search indexer, as the server runs it after writes.
    pub async fn index(&self) {
        let report = Indexer::new(self.store.clone(), self.meaning.clone())
            .execute()
            .await
            .unwrap();
        assert!(report.failed.is_empty(), "{:?}", report.failed);
    }

    /// A new project with its admin.
    pub async fn project(&self, slug: &str, admin: &str) -> Person {
        let created = self
            .app
            .init_project
            .execute(InitProjectInput {
                slug: ProjectSlug::parse(slug).unwrap(),
                admin: new_member(admin),
            })
            .await
            .unwrap();
        self.sign_in(created.token.expose()).await
    }

    /// A new member of the admin's project.
    pub async fn member(&self, admin: &Person, handle: &str, role: Role) -> Person {
        let created = self
            .app
            .create_member
            .execute(
                &admin.actor,
                CreateMemberInput {
                    member: new_member(handle),
                    role,
                },
            )
            .await
            .unwrap();
        self.sign_in(created.token.expose()).await
    }

    /// Applies a settings document written as JSON.
    pub async fn settings(&self, admin: &Person, document: Value) {
        let document: SettingsDocument = serde_json::from_value(document).unwrap();
        self.app
            .apply_settings
            .execute(&admin.actor, document)
            .await
            .unwrap();
    }

    /// Signs in with a member's token.
    pub async fn sign_in(&self, token: &str) -> Person {
        let actor = self.app.authenticate.execute(token).await.unwrap();
        Person {
            token: token.to_owned(),
            actor,
        }
    }

    /// Sends a request from [`PEER`].
    pub async fn call(
        &self,
        method: Method,
        path: &str,
        token: Option<&str>,
        body: Option<Value>,
    ) -> Answer {
        let request = request(method, path, token, body.map(|b| b.to_string()));
        self.send(request, PEER).await
    }

    /// `GET` as `who`.
    pub async fn get(&self, who: &Person, path: &str) -> Answer {
        self.call(Method::GET, path, Some(&who.token), None).await
    }

    /// `POST` with a JSON body as `who`.
    pub async fn post(&self, who: &Person, path: &str, body: Value) -> Answer {
        self.call(Method::POST, path, Some(&who.token), Some(body))
            .await
    }

    /// `PUT` with a JSON body as `who`.
    pub async fn put(&self, who: &Person, path: &str, body: Value) -> Answer {
        self.call(Method::PUT, path, Some(&who.token), Some(body))
            .await
    }

    /// `PUT` with a plain-text body as `who`.
    pub async fn put_text(&self, who: &Person, path: &str, body: &str) -> Answer {
        let request = Request::builder()
            .method(Method::PUT)
            .uri(path)
            .header(header::AUTHORIZATION, format!("Bearer {}", who.token))
            .header(header::CONTENT_TYPE, "text/plain")
            .body(Body::from(body.to_owned()))
            .unwrap();
        self.send(request, PEER).await
    }

    /// `DELETE` as `who`.
    pub async fn delete(&self, who: &Person, path: &str) -> Answer {
        self.call(Method::DELETE, path, Some(&who.token), None)
            .await
    }

    /// Sends a request from [`PEER`] and answers the response itself, its body unread, for answers
    /// that stream.
    pub async fn open(&self, mut request: Request<Body>) -> axum::response::Response {
        let peer: SocketAddr = PEER.parse().unwrap();
        request.extensions_mut().insert(ConnectInfo(peer));
        self.router.clone().oneshot(request).await.unwrap()
    }

    /// Serves the router on an ephemeral port of the loopback address until the world's shutdown is
    /// given; answers the address and the task that ends once serving stopped.
    pub async fn serve(&self) -> (SocketAddr, tokio::task::JoinHandle<()>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let service = self
            .router
            .clone()
            .into_make_service_with_connect_info::<SocketAddr>();
        let mut stop = self.shutdown.signal();
        let served = tokio::spawn(async move {
            axum::serve(listener, service)
                .with_graceful_shutdown(async move { stop.stopped().await })
                .await
                .unwrap();
        });
        (address, served)
    }

    /// Starts a thread as `who` and answers its id.
    pub async fn thread(&self, who: &Person, to: Value, subject: &str, body: &str) -> u64 {
        let mut request = serde_json::json!({
            "subject": subject, "label": "laptop/mcp", "body": body,
        });
        if to == "project" {
            request["to_project"] = Value::Bool(true);
        } else {
            request["to"] = to;
        }
        let answer = self.post(who, "/v1/threads", request).await;
        assert_eq!(answer.status, StatusCode::CREATED, "{}", answer.body);
        answer.body["thread"]["id"].as_u64().unwrap()
    }

    /// Sends a request built by the test, as if from `peer`.
    pub async fn send(&self, mut request: Request<Body>, peer: &str) -> Answer {
        let peer: SocketAddr = peer.parse().unwrap();
        request.extensions_mut().insert(ConnectInfo(peer));
        let response = self.router.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap()
        };
        Answer {
            status,
            headers,
            body,
        }
    }

    /// Registers a session of `who` and answers its id.
    pub async fn session(&self, who: &Person, host: &str) -> u64 {
        let answer = self
            .post(
                who,
                "/v1/sessions",
                serde_json::json!({"host": host, "label": format!("{host}/mcp"), "agent": "agent"}),
            )
            .await;
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
        answer.body["session_id"].as_u64().unwrap()
    }

    /// Creates an item and answers its id.
    pub async fn item(&self, who: &Person, reference: Option<&str>, title: &str) -> u64 {
        let mut body = serde_json::json!({ "title": title });
        if let Some(reference) = reference {
            body["ref"] = Value::from(reference);
        }
        let answer = self.post(who, "/v1/items", body).await;
        assert!(answer.status.is_success(), "{}", answer.body);
        answer.body["item"]["id"].as_u64().unwrap()
    }
}

/// What a world's router is wired from.
struct Wiring<'a> {
    fakes: &'a Fakes,
    store: &'a Arc<SqliteStore>,
    notifier: &'a Arc<BroadcastNotifier>,
    shutdown: &'a Shutdown,
    options: HttpOptions,
    stream: StreamOptions,
    notify: Option<&'a NotifyConfig>,
    tokens: Arc<dyn TokenGenerator>,
    meaning: Meaning,
    tracker: &'a TrackerTokens,
    connected: bool,
    github: Option<Arc<GitHubTracker>>,
    files_limit: u64,
}

impl Wiring<'_> {
    /// The use cases, the tracker tokens they read and the router over the store, the fakes
    /// behind the clock, ids, secrets and the tracker (none when the world is not connected to
    /// one).
    fn wire(self) -> (Arc<UseCases>, Arc<dyn TrackerCredentials>, Router) {
        let options = HttpOptions {
            clock: self.fakes.clock.clone(),
            tokens: self.tokens.clone(),
            ..self.options
        };
        let notify = notify_parts(self.notify).unwrap();
        let similarity: Arc<dyn ItemSimilarity> = Arc::new(StoredSimilarity::new(
            self.store.clone(),
            self.meaning.clone(),
        ));
        let deps = Dependencies {
            store: self.store.clone(),
            similarity,
            notifier: self.notifier.clone(),
            channels: notify.channels,
            link_inbox: notify.link_inbox,
            mailer: notify.mailer,
            public_url: notify.public_url,
            tokens: self.tokens,
            tracker_tokens: self.tracker.clone(),
            files_limit: self.files_limit,
            packing: self.store.clone(),
            joint_texts: Arc::new(YjsTexts),
            trial_knowledge: options.trial_knowledge,
            ..self.fakes.dependencies()
        };
        let deps = if let Some(github) = self.github {
            Dependencies {
                tracker: Some(github.clone()),
                board_catalog: Some(github.clone()),
                tracker_ingest: Some(github.clone()),
                tracker_forge: Some(github.clone()),
                review_reader: Some(github),
                ..deps
            }
        } else if self.connected {
            deps
        } else {
            Dependencies {
                tracker: None,
                board_catalog: None,
                tracker_ingest: None,
                tracker_forge: None,
                review_reader: None,
                ..deps
            }
        };
        let credentials = deps.credentials();
        let app = Arc::new(UseCases::new(&deps));
        let streams = EventStreams::new(self.notifier.clone(), self.shutdown.signal(), self.stream);
        let search = Arc::new(SearchItems::new(self.store.clone(), self.meaning));
        let router = router(app.clone(), search, streams, options);
        (app, credentials, router)
    }
}

/// A request with an optional bearer token and an optional JSON body.
pub fn request(
    method: Method,
    path: &str,
    token: Option<&str>,
    body: Option<String>,
) -> Request<Body> {
    let mut builder = Request::builder().method(method).uri(path);
    if let Some(token) = token {
        builder = builder.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    match body {
        Some(body) => builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body))
            .unwrap(),
        None => builder.body(Body::empty()).unwrap(),
    }
}

/// The checkout a test's session works in alone, as its client names it: a token of its own,
/// made from the session's id.
pub fn checkout_of(session: u64) -> String {
    format!("{session:032x}")
}

/// A member about to join.
pub fn new_member(handle: &str) -> NewMember {
    NewMember {
        handle: Handle::parse(handle).unwrap(),
        display_name: DisplayName::parse(handle).unwrap(),
        external_login: None,
    }
}

/// Settings with two repositories: `api` with the areas `billing` and `search` and a shared
/// lock file, `web` with `checkout` and its own `billing`.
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
                "areas": [
                    {"name": "checkout", "paths": ["app/checkout/**"]},
                    {"name": "billing", "paths": ["app/billing/**"]}
                ]
            }
        ]
    })
}

/// Asserts the exact error shape: `{"error": {"code", "message"}}` and nothing else but `details`.
pub fn assert_error(answer: &Answer, status: StatusCode, code: &str) {
    assert_eq!(answer.status, status, "{}", answer.body);
    let error = answer.body["error"].as_object().unwrap();
    assert_eq!(error["code"], code, "{}", answer.body);
    let message = error["message"].as_str().unwrap();
    assert!(message.ends_with('.') && !message.is_empty(), "{message}");
    assert!(
        error
            .keys()
            .all(|key| ["code", "message", "details"].contains(&key.as_str())),
        "{}",
        answer.body
    );
    assert_eq!(answer.body.as_object().unwrap().len(), 1, "{}", answer.body);
    assert_eq!(answer.headers[header::CONTENT_TYPE], "application/json");
}
