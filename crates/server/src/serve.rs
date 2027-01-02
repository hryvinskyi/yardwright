//! The composition root: the store, the adapters and the use cases built once from the
//! configuration, and the router served until the process is told to stop.
//!
//! The outside channels are built first, the key members' tracker tokens are encrypted under is
//! read next, and the connection to GitHub (at `YW_GITHUB_API_URL`) after it, so a channel that
//! cannot be set up, a key file that breaks its rules or a GitHub address that is no URL is refused
//! before the database is touched. That one connection checks every token stored, writes to the
//! tracker and reads its boards, each call under the token of the member it is made for. The
//! embedding model, when one is configured, is loaded before the address is bound; a model that
//! cannot be loaded leaves items and definitions of code matched by their words. A server holds its
//! database file for as long as it runs (see [`crate::hold`]), so a second server, a restore or a
//! migration refuses that file meanwhile. The graphs of code stand in a file of their own, which is
//! held in the same way; when it cannot be used, everything else is served (see
//! [`crate::code_graphs`]). The same holds for the index by which notes are found (see
//! [`crate::knowledge`]), whose model is loaded once there are notes.
//!
//! Stopping goes in this order: the listener closes, so no connection is accepted any more; the
//! event streams end; what people wrote into open documents is stored and told, and their connections close; the
//! requests in flight and those connections together are given [`SHUTDOWN_GRACE`] to finish; the sweep
//! stops, finishing a sweep it is running, the tracker worker stops, finishing a pass it is
//! running, the tracker ingest and the forge stop, each finishing a pass it is running, the checks
//! and the sweep of the code graphs stop, each finishing a pass it is running, the search indexer
//! stops, finishing a pass over the items or the portion of notes and definitions it is at, the
//! rewriting of links and the making of versions of what was written live stop where they are, the notifier stops, finishing a pass it is running and
//! recording what it sent, the retention stops, finishing a pass
//! it is running, and the snapshot schedule stops, finishing a snapshot it is writing; the
//! write-ahead log is checkpointed into the database; the store closes.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use thiserror::Error;
use tokio::net::TcpListener;
use tokio::task::spawn_blocking;

use yw_app::Dependencies;
use yw_app::ports::{Meaning, TrackerOff, TrackerTokens};
use yw_app::use_cases::UseCases;
use yw_domain::hot_rule::HotRuleRegistry;
use yw_domain::item::AttachedFile;
use yw_domain::ref_scheme::RefSchemeRegistry;
use yw_search::{Indexer, SearchItems, StoredSimilarity};
use yw_store_sqlite::SqliteStore;
use yw_tracker_github::{GitHubError, GitHubSettings, GitHubTracker};

use crate::adapters::{
    BlockingThreads, BroadcastNotifier, OsTokens, Sha256Hasher, SystemClock, TimeIds, TimerPacer,
};
use crate::client_ip::ClientIpPolicy;
use crate::code_graphs::{
    CHECK_AGAIN, CodeGraphs, GraphLimits, SWEEP_GRAPHS_EVERY, run_checks, run_graph_sweep,
};
use crate::config::{Config, EmbedConfig};
use crate::gathering::{GATHER_EVERY, run_gathering};
use crate::hold::{DatabaseHold, HoldError};
use crate::http::{HttpOptions, router};
use crate::indexing::{AfterItems, INDEX_EVERY, run_indexer};
use crate::joint_texts::YjsTexts;
use crate::knowledge::{KnowledgeSearch, NotesModel};
use crate::live::{LiveDocuments, LiveOptions};
use crate::meaning::meaning;
use crate::notifier::{NOTIFY_EVERY, run_notifier};
use crate::notify::{ChannelSetupError, NotifyParts, notify_parts};
use crate::relinking::{RELINK_EVERY, run_relinking};
use crate::retention::{RETAIN_EVERY, run_retention};
use crate::snapshot::{Snapshots, run_schedule};
use crate::stream::{EventStreams, Shutdown, StreamOptions};
use crate::sweep::{SWEEP_EVERY, run_sweeper};
use crate::token_key::{NamedBy, TokenKeyError, load, tracker_tokens};
use crate::tracker_reading::{FORGE_EVERY, INGEST_EVERY, run_tracker_reading};
use crate::tracker_worker::{WRITE_EVERY, run_tracker_worker};

/// How many wake-ups a slow follower of the event log may fall behind before it misses some.
const WAKEUP_BACKLOG: usize = 1024;

/// How long the requests in flight are given to finish once the server is told to stop.
pub const SHUTDOWN_GRACE: Duration = Duration::from_secs(10);

/// Why the server stopped before it could serve, or while serving.
#[derive(Debug, Error)]
pub enum ServeError {
    /// A configured notification channel could not be set up.
    #[error(transparent)]
    Channel(ChannelSetupError),
    /// The key file members' tracker tokens are encrypted under cannot be used.
    #[error(transparent)]
    TokenKey(TokenKeyError),
    /// The connection to GitHub could not be set up.
    #[error("the connection to GitHub named by YW_GITHUB_API_URL could not be set up: {0}")]
    GitHub(GitHubError),
    /// Another process holds the database file.
    #[error("another server, a restore or a migration holds the database named by YW_DATABASE")]
    Held(#[source] HoldError),
    /// The lock file beside the database could not be opened.
    #[error("the lock file beside the database named by YW_DATABASE could not be opened")]
    Lock(#[source] HoldError),
    /// The database could not be opened or migrated.
    #[error("the database named by YW_DATABASE could not be opened")]
    Database(#[source] yw_store_sqlite::OpenError),
    /// The address could not be bound.
    #[error("the address named by YW_LISTEN could not be bound")]
    Bind(#[source] std::io::Error),
    /// Serving failed.
    #[error("the server stopped on an error")]
    Serve(#[source] std::io::Error),
}

/// The use cases over a store, with the production adapters of every other port and the reference
/// schemes this crate ships, sending on no outside channel, finding similar items by their
/// words alone, keeping no tracker tokens and with no connection to the tracker, so a project's
/// tracker settings are refused.
pub fn use_cases(store: Arc<SqliteStore>, notifier: Arc<BroadcastNotifier>) -> UseCases {
    use_cases_with(
        store,
        notifier,
        Outside {
            ref_schemes: Arc::new(RefSchemeRegistry::standard()),
            notify: NotifyParts::default(),
            meaning: Meaning::Off,
            tracker: TrackerTokens::Off(TrackerOff::NoKey),
            github: None,
            files_limit: AttachedFile::MOST_IN_PROJECT,
            mail_sign_in: true,
            trial_knowledge: false,
        },
    )
}

/// What the use cases of a server are configured with beside its store.
pub struct Outside {
    /// The schemes references are read through.
    pub ref_schemes: Arc<RefSchemeRegistry>,
    /// The channels members are told through, which [`notify_parts`] builds.
    pub notify: NotifyParts,
    /// How the index finds similar items by meaning.
    pub meaning: Meaning,
    /// How members' tracker tokens are kept.
    pub tracker: TrackerTokens,
    /// Where the tracker is written to and its boards are read; without it, a project's tracker
    /// settings are refused.
    pub github: Option<Arc<GitHubTracker>>,
    /// The most bytes the files of one project hold together.
    pub files_limit: u64,
    /// Whether members may sign in by a link sent to their address.
    pub mail_sign_in: bool,
    /// Whether projects may turn on a knowledge base.
    pub trial_knowledge: bool,
}

/// The use cases over a store, with the production adapters of every other port, configured as
/// `outside` says.
pub fn use_cases_with(
    store: Arc<SqliteStore>,
    notifier: Arc<BroadcastNotifier>,
    outside: Outside,
) -> UseCases {
    UseCases::new(&dependencies(store, notifier, outside))
}

/// What the use cases over a store are built from, as [`use_cases_with`] says.
fn dependencies(
    store: Arc<SqliteStore>,
    notifier: Arc<BroadcastNotifier>,
    outside: Outside,
) -> Dependencies {
    let Outside {
        ref_schemes,
        notify,
        meaning,
        tracker,
        github,
        files_limit,
        mail_sign_in,
        trial_knowledge,
    } = outside;
    Dependencies {
        similarity: Arc::new(StoredSimilarity::new(store.clone(), meaning)),
        erasing: store.clone(),
        packing: store.clone(),
        joint_texts: Arc::new(YjsTexts),
        store,
        clock: Arc::new(SystemClock),
        ids: Arc::new(TimeIds::default()),
        tokens: Arc::new(OsTokens),
        hasher: Arc::new(Sha256Hasher),
        notifier,
        hot_rules: Arc::new(HotRuleRegistry::standard()),
        ref_schemes,
        channels: notify.channels,
        link_inbox: notify.link_inbox,
        mailer: notify.mailer,
        mail_sign_in,
        public_url: notify.public_url,
        tracker_tokens: tracker,
        tracker: github
            .clone()
            .map(|github| -> Arc<dyn yw_app::ports::Tracker> { github }),
        board_catalog: github
            .clone()
            .map(|github| -> Arc<dyn yw_app::ports::BoardCatalog> { github }),
        tracker_ingest: github
            .clone()
            .map(|github| -> Arc<dyn yw_app::ports::TrackerIngest> { github }),
        tracker_forge: github
            .clone()
            .map(|github| -> Arc<dyn yw_app::ports::TrackerForge> { github }),
        review_reader: github.map(|github| -> Arc<dyn yw_app::ports::ReviewReader> { github }),
        pacer: Arc::new(TimerPacer),
        files_limit,
        offload: Arc::new(BlockingThreads),
        trial_knowledge,
    }
}

/// Builds the outside channels, takes the hold on the database, opens the store, starts the
/// notifier when a channel is configured and the snapshot schedule when snapshots are, binds the
/// address and serves until `shutdown` resolves; then stops in the order the module describes.
///
/// # Errors
/// [`ServeError`] naming what failed.
pub async fn serve(
    config: Config,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> Result<(), ServeError> {
    let notify = notify_parts(config.notify.as_ref()).map_err(ServeError::Channel)?;
    let telling = !notify.channels.is_empty();
    if telling {
        let kinds: Vec<&str> = notify.channels.kinds().map(|kind| kind.key()).collect();
        tracing::info!(
            channels = %kinds.join(","),
            "members are told outside their sessions through these channels"
        );
    } else {
        tracing::info!(
            "no notification channel is configured; members are told only in their sessions"
        );
    }
    let key = config
        .token_key
        .as_deref()
        .map(|file| load(file, NamedBy::Variable))
        .transpose()
        .map_err(ServeError::TokenKey)?;
    let github = Arc::new(
        GitHubTracker::new(
            GitHubSettings::new(&config.github_api),
            Arc::new(SystemClock),
        )
        .map_err(ServeError::GitHub)?,
    );
    let tracker = tracker_tokens(key, Some(github.clone()));
    let hold = DatabaseHold::take(&config.database).map_err(|error| match error {
        HoldError::Held { .. } => ServeError::Held(error),
        HoldError::Io { .. } => ServeError::Lock(error),
    })?;
    let store = Arc::new(
        SqliteStore::open(&config.database)
            .await
            .map_err(ServeError::Database)?,
    );
    let embed = config.embed.clone();
    let meaning = match spawn_blocking(move || meaning(embed.as_ref())).await {
        Ok(meaning) => meaning,
        Err(error) => {
            tracing::error!(error = %error, "matching by meaning is off; loading the embedding model ended abnormally");
            Meaning::Off
        }
    };
    let notifier = Arc::new(BroadcastNotifier::new(WAKEUP_BACKLOG));
    let ref_schemes = Arc::new(RefSchemeRegistry::standard());
    let deps = dependencies(
        store.clone(),
        notifier.clone(),
        Outside {
            ref_schemes: ref_schemes.clone(),
            notify,
            meaning: meaning.clone(),
            tracker,
            github: Some(github),
            files_limit: config.files_limit,
            mail_sign_in: config.mail_sign_in,
            trial_knowledge: config.trial_knowledge,
        },
    );
    let app = Arc::new(UseCases::new(&deps));
    let file = config.knowledge_database.filter(|_| config.trial_knowledge);
    let knowledge = knowledge_search(deps.clone(), file, config.knowledge_model).await;
    let code = code_graphs(deps, config.code_database, meaning.clone()).await;
    let search = Arc::new(SearchItems::new(store.clone(), meaning.clone()));
    let stopping = Shutdown::new();
    let sweeper = tokio::spawn(run_sweeper(app.clone(), SWEEP_EVERY, stopping.signal()));
    let writer = tokio::spawn(run_tracker_worker(
        app.clone(),
        WRITE_EVERY,
        stopping.signal(),
    ));
    let ingest_app = app.clone();
    let reader = tokio::spawn(run_tracker_reading(
        "ingest",
        INGEST_EVERY,
        stopping.signal(),
        move || {
            let app = ingest_app.clone();
            async move { app.tracker_ingest.execute().await }
        },
    ));
    let forge_app = app.clone();
    let forge = tokio::spawn(run_tracker_reading(
        "forge",
        FORGE_EVERY,
        stopping.signal(),
        move || {
            let app = forge_app.clone();
            async move { app.tracker_forge.execute().await }
        },
    ));
    let graphs = if let CodeGraphs::On(graphs) = &code {
        vec![
            tokio::spawn(run_checks(graphs.clone(), CHECK_AGAIN, stopping.signal())),
            tokio::spawn(run_graph_sweep(
                graphs.clone(),
                SWEEP_GRAPHS_EVERY,
                stopping.signal(),
            )),
        ]
    } else {
        Vec::new()
    };
    let definitions = match &code {
        CodeGraphs::On(graphs) => graphs.describing(),
        CodeGraphs::Off | CodeGraphs::Unusable => None,
    };
    let (notes, links) = match &knowledge {
        KnowledgeSearch::On(knowledge) => {
            (Some(knowledge.indexing()), Some(knowledge.link_checks()))
        }
        KnowledgeSearch::Off | KnowledgeSearch::Unusable => (None, None),
    };
    let indexer = tokio::spawn(run_indexer(
        Arc::new(Indexer::new(store.clone(), meaning)),
        AfterItems {
            notes,
            links,
            definitions,
        },
        INDEX_EVERY,
        notifier.subscribe(),
        stopping.signal(),
    ));
    let relinking = tokio::spawn(run_relinking(
        app.clone(),
        RELINK_EVERY,
        notifier.subscribe(),
        stopping.signal(),
    ));
    let gathering = tokio::spawn(run_gathering(app.clone(), GATHER_EVERY, stopping.signal()));
    let live = LiveDocuments::new(
        app.clone(),
        stopping.signal(),
        LiveOptions {
            public_url: config.notify.map(|notify| notify.public_url),
            ..LiveOptions::default()
        },
    );
    let watching = tokio::spawn(live.clone().watch(notifier.subscribe()));
    let sender =
        telling.then(|| tokio::spawn(run_notifier(app.clone(), NOTIFY_EVERY, stopping.signal())));
    let retention = tokio::spawn(run_retention(app.clone(), RETAIN_EVERY, stopping.signal()));
    let schedule = match &config.snapshots {
        Some(snapshots) => {
            let every = snapshots.every;
            let snapshots = Arc::new(Snapshots::new(
                store.clone(),
                Arc::new(SystemClock),
                snapshots,
            ));
            Some(tokio::spawn(run_schedule(
                snapshots,
                every,
                stopping.signal(),
            )))
        }
        None => {
            tracing::warn!("snapshots are off; set YW_SNAPSHOT_DIR to take them");
            None
        }
    };
    let streams = EventStreams::new(notifier, stopping.signal(), StreamOptions::default());
    let options = HttpOptions {
        client_ip: ClientIpPolicy::new(config.proxy),
        versions: config.versions,
        new_projects: config.new_projects,
        support_url: config.support_url,
        trial_knowledge: config.trial_knowledge,
        ref_schemes,
        code,
        knowledge,
        live: Some(live.clone()),
        ..HttpOptions::default()
    };
    let listener = TcpListener::bind(config.listen)
        .await
        .map_err(ServeError::Bind)?;
    let address = listener.local_addr().map_err(ServeError::Bind)?;
    tracing::info!(address = %address, "listening");
    let service =
        router(app, search, streams, options).into_make_service_with_connect_info::<SocketAddr>();
    let mut began = stopping.signal();
    let serving = axum::serve(listener, service)
        .with_graceful_shutdown(async move { began.stopped().await })
        .into_future();
    tokio::pin!(serving);
    let served = tokio::select! {
        served = &mut serving => served.map_err(ServeError::Serve),
        () = shutdown => {
            tracing::info!(grace_s = SHUTDOWN_GRACE.as_secs(), "stopping: no new connections, the event streams end, requests in flight may finish");
            stopping.stop();
            let both = async { tokio::join!(&mut serving, live.ended()).0 };
            match tokio::time::timeout(SHUTDOWN_GRACE, both).await {
                Ok(served) => served.map_err(ServeError::Serve),
                Err(_) => {
                    tracing::warn!("requests were still running when the grace period ended; stopping without them");
                    Ok(())
                }
            }
        }
    };
    stopping.stop();
    if let Err(error) = sweeper.await {
        tracing::error!(error = %error, "the sweep ended abnormally");
    }
    if let Err(error) = writer.await {
        tracing::error!(error = %error, "the tracker worker ended abnormally");
    }
    if let Err(error) = reader.await {
        tracing::error!(error = %error, "the tracker ingest ended abnormally");
    }
    if let Err(error) = forge.await {
        tracing::error!(error = %error, "the forge ended abnormally");
    }
    for task in graphs {
        if let Err(error) = task.await {
            tracing::error!(error = %error, "the work that keeps the code graphs in order ended abnormally");
        }
    }
    if let Err(error) = indexer.await {
        tracing::error!(error = %error, "the search indexer ended abnormally");
    }
    for task in [watching, gathering] {
        if let Err(error) = task.await {
            tracing::error!(error = %error, "the work that looks after open documents ended abnormally");
        }
    }
    if let Err(error) = relinking.await {
        tracing::error!(error = %error, "the rewriting of links ended abnormally");
    }
    if let Some(sender) = sender
        && let Err(error) = sender.await
    {
        tracing::error!(error = %error, "the notifier ended abnormally");
    }
    if let Err(error) = retention.await {
        tracing::error!(error = %error, "the retention ended abnormally");
    }
    if let Some(schedule) = schedule
        && let Err(error) = schedule.await
    {
        tracing::error!(error = %error, "the snapshot schedule ended abnormally");
    }
    match store.checkpoint().await {
        Ok(checkpoint) if checkpoint.complete => {
            tracing::info!(
                frames = checkpoint.frames,
                "the write-ahead log is checkpointed"
            );
        }
        Ok(checkpoint) => {
            tracing::warn!(
                frames = checkpoint.frames,
                moved = checkpoint.moved,
                "the write-ahead log is checkpointed in part; a connection was still in use"
            );
        }
        Err(error) => {
            tracing::error!(error = %error, cause = ?error, "the write-ahead log could not be checkpointed");
        }
    }
    store.close().await;
    drop(hold);
    tracing::info!("stopped");
    served
}

/// The graphs of code in this file, unless they are turned off.
async fn code_graphs(deps: Dependencies, file: Option<PathBuf>, meaning: Meaning) -> CodeGraphs {
    let Some(file) = file else {
        tracing::info!("no graphs of code are kept; YW_CODE_DATABASE turns them off");
        return CodeGraphs::Off;
    };
    let open = move || CodeGraphs::open(&deps, &file, GraphLimits::default(), meaning);
    spawn_blocking(open).await.unwrap_or_else(|error| {
        tracing::error!(error = %error, "opening the graphs of code ended abnormally; everything else is served");
        CodeGraphs::Unusable
    })
}

/// The search of notes over the index in this file, when the server has one.
async fn knowledge_search(
    deps: Dependencies,
    file: Option<PathBuf>,
    model: Option<EmbedConfig>,
) -> KnowledgeSearch {
    let Some(file) = file else {
        return KnowledgeSearch::Off;
    };
    let model = Arc::new(NotesModel::of(model));
    let open = move || KnowledgeSearch::open(&deps, &file, model);
    spawn_blocking(open).await.unwrap_or_else(|error| {
        tracing::error!(error = %error, "opening the index of the notes ended abnormally; everything else is served");
        KnowledgeSearch::Unusable
    })
}

/// Resolves when the process is asked to stop: Ctrl-C, or `SIGTERM` where there are signals.
pub async fn shutdown_signal() {
    let interrupt = async {
        if tokio::signal::ctrl_c().await.is_err() {
            std::future::pending::<()>().await;
        }
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        () = interrupt => {}
        () = terminate => {}
    }
}
