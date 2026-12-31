//! The HTTP router: every route, the API's and the browser pages', the layers around them, and the
//! state the handlers share.
//!
//! Every answer carries `Cache-Control: no-store` unless its handler set its own, so a cache in
//! front never keeps one. A request body is read up to [`BODY_LIMIT`]; a request is answered within
//! the configured timeout or refused with `timeout` — for the event stream, the time until its
//! answer starts, not the stream that follows. The routes that carry a file's content stand apart:
//! they read as much as one file holds and have a longer time of their own ([`FileTrafficOptions`]).
//! The log line of a request says how it was answered and how long that took. The method and the path are
//! on its span, which the log does not print; no header is in either.

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::error_handling::HandleErrorLayer;
use axum::extract::DefaultBodyLimit;
use axum::http::{HeaderValue, Request, header};
use axum::middleware;
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, patch, post, put};
use tower::ServiceBuilder;
use tower::timeout::TimeoutLayer;
use tower::timeout::error::Elapsed;
use tower_http::catch_panic::CatchPanicLayer;
use tower_http::set_header::SetResponseHeaderLayer;
use tower_http::trace::{DefaultOnResponse, TraceLayer};
use tracing::Level;

use yw_app::ports::{Clock, TokenGenerator};
use yw_app::use_cases::{NewProjects, UseCases};
use yw_domain::forge::ForgeRegistry;
use yw_domain::ref_scheme::RefSchemeRegistry;
use yw_search::SearchItems;

use crate::adapters::{OsTokens, SystemClock};
use crate::client_ip::ClientIpPolicy;
use crate::deadline::Deadline;
use crate::error::ApiError;
use crate::file_traffic::{FileTraffic, FileTrafficOptions};
use crate::rate_limit::{AuthLimiter, LimitPolicy};
use crate::routes;
use crate::stream::EventStreams;
use crate::ui::{self, language};
use crate::versions::{self, ClientVersions, VERSION_ROUTE};

/// The largest request body read, in bytes. A message of 16 KiB grows on the wire — JSON escapes a
/// control character to six bytes, a form percent-encodes a non-ASCII byte to three — and still
/// fits with the other fields.
pub const BODY_LIMIT: usize = 128 * 1024;

/// The largest body of an importer's batch, in bytes: room for the most items a batch may report,
/// each with a long title, its hints and its blockers.
pub const IMPORT_BODY_LIMIT: usize = 2 * 1024 * 1024;

/// How long a request may take when nothing else is configured.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

/// How the router treats the network around it, and the clock and secrets its pages use.
#[derive(Clone)]
pub struct HttpOptions {
    /// How the client's address is told.
    pub client_ip: ClientIpPolicy,
    /// The limit on failed sign-ins.
    pub limits: LimitPolicy,
    /// The limit on links to sign in asked for by mail.
    pub link_limits: LimitPolicy,
    /// How long a request may take.
    pub timeout: Duration,
    /// How many files may be on their way at once, and for how long each.
    pub files: FileTrafficOptions,
    /// The time the pages show and count from.
    pub clock: Arc<dyn Clock>,
    /// Where the secrets of the sign-in form come from.
    pub tokens: Arc<dyn TokenGenerator>,
    /// The oldest client served and the client recommended.
    pub versions: ClientVersions,
    /// Who makes projects on this server.
    pub new_projects: NewProjects,
    /// Where the operator takes reports of problems with yw, when they take them themselves.
    pub support_url: Option<String>,
    /// The reference schemes the pages name tickets and trackers' pages by: the same registry the
    /// use cases hold, so a page and an answer of the API read a reference alike.
    pub ref_schemes: Arc<RefSchemeRegistry>,
    /// The forges whose pages the pages link a repository's issues, branches, files and commits
    /// to.
    pub forges: Arc<ForgeRegistry>,
}

impl Default for HttpOptions {
    fn default() -> Self {
        Self {
            client_ip: ClientIpPolicy::new(None),
            limits: LimitPolicy::default(),
            link_limits: LimitPolicy::for_links(),
            timeout: REQUEST_TIMEOUT,
            files: FileTrafficOptions::default(),
            clock: Arc::new(SystemClock),
            tokens: Arc::new(OsTokens),
            versions: ClientVersions::default(),
            new_projects: NewProjects::Operator,
            support_url: None,
            ref_schemes: Arc::new(RefSchemeRegistry::standard()),
            forges: Arc::new(ForgeRegistry::standard()),
        }
    }
}

impl fmt::Debug for HttpOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HttpOptions")
            .field("client_ip", &self.client_ip)
            .field("limits", &self.limits)
            .field("link_limits", &self.link_limits)
            .field("timeout", &self.timeout)
            .field("files", &self.files)
            .field("versions", &self.versions)
            .field("new_projects", &self.new_projects)
            .field("support_url", &self.support_url)
            .finish_non_exhaustive()
    }
}

/// What every handler can reach.
#[derive(Clone)]
pub struct AppState {
    /// The use cases.
    pub(crate) app: Arc<UseCases>,
    /// The search of a project's items.
    pub(crate) search: Arc<SearchItems>,
    /// The failed sign-ins per address.
    pub(crate) limiter: Arc<AuthLimiter>,
    /// The links to sign in asked for per address.
    pub(crate) link_limiter: Arc<AuthLimiter>,
    /// How the client's address is told.
    pub(crate) client_ip: Arc<ClientIpPolicy>,
    /// The event streams.
    pub(crate) streams: EventStreams,
    /// The time the pages show and count from.
    pub(crate) clock: Arc<dyn Clock>,
    /// Where the secrets of the sign-in form come from.
    pub(crate) tokens: Arc<dyn TokenGenerator>,
    /// The oldest client served and the client recommended.
    pub(crate) versions: Arc<ClientVersions>,
    /// Who makes projects on this server.
    pub(crate) new_projects: NewProjects,
    /// Where the operator takes reports of problems with yw, when they take them themselves.
    pub(crate) support_url: Option<Arc<str>>,
    /// The reference schemes the pages read references by.
    pub(crate) ref_schemes: Arc<RefSchemeRegistry>,
    /// The forges the pages link a repository's pages to.
    pub(crate) forges: Arc<ForgeRegistry>,
    /// The files on their way in and out.
    pub(crate) files: Arc<FileTraffic>,
}

/// The router over these use cases and this search, its event streams woken and ended through
/// `streams`.
pub fn router(
    app: Arc<UseCases>,
    search: Arc<SearchItems>,
    streams: EventStreams,
    options: HttpOptions,
) -> Router {
    let versions = Arc::new(options.versions);
    let state = AppState {
        app,
        search,
        limiter: Arc::new(AuthLimiter::new(options.limits)),
        link_limiter: Arc::new(AuthLimiter::new(options.link_limits)),
        client_ip: Arc::new(options.client_ip),
        streams,
        clock: options.clock,
        tokens: options.tokens,
        versions: versions.clone(),
        new_projects: options.new_projects,
        support_url: options.support_url.map(Arc::from),
        ref_schemes: options.ref_schemes,
        forges: options.forges,
        files: Arc::new(FileTraffic::new(options.files)),
    };
    let api = Router::new()
        .route("/health", get(routes::health))
        .route(VERSION_ROUTE, get(routes::version::version))
        .route("/v1/me", get(routes::me::me))
        .route("/v1/me/notify", get(routes::notify::list))
        .route("/v1/me/notify/confirm", post(routes::notify::confirm))
        .route(
            "/v1/me/notify/{kind}",
            put(routes::notify::set).delete(routes::notify::remove),
        )
        .route(
            "/v1/tracker/token",
            get(routes::tracker::status)
                .delete(routes::tracker::clear)
                .merge(
                    put(routes::tracker::set)
                        .layer(DefaultBodyLimit::max(routes::tracker::TOKEN_BODY_LIMIT)),
                ),
        )
        .route("/v1/tracker/tokens", get(routes::tracker::list))
        .route("/v1/tracker/status", get(routes::tracker::tracker_status))
        .route("/v1/tracker/comments", post(routes::tracker::comment))
        .route("/v1/tracker/labels", post(routes::tracker::label))
        .route("/v1/members", get(routes::members::list))
        .route("/v1/sessions", post(routes::sessions::register))
        .route("/v1/sessions/{id}/end", post(routes::sessions::end))
        .route("/v1/sign-in-tickets", post(routes::sign_in_tickets::issue))
        .route("/v1/heartbeat", post(routes::sessions::heartbeat))
        .route(
            "/v1/items",
            get(routes::items::list).post(routes::items::create).merge(
                put(routes::item_batches::upsert).layer(DefaultBodyLimit::max(IMPORT_BODY_LIMIT)),
            ),
        )
        .route("/v1/ready", get(routes::ready::list))
        .route("/v1/search", get(routes::search::search))
        .route(
            "/v1/items/{id}",
            get(routes::items::get).patch(routes::item_work::edit),
        )
        .route("/v1/items/{id}/move", post(routes::item_work::move_item))
        .route("/v1/items/{id}/holds", post(routes::item_work::hold))
        .route(
            "/v1/items/{id}/run-question-hold",
            get(routes::item_work::find_run_question_hold)
                .post(routes::item_work::hold_run_question),
        )
        .route(
            "/v1/items/{id}/holds/{hold}",
            delete(routes::item_work::lift),
        )
        .route("/v1/run-questions", get(routes::run_questions::list))
        .route(
            "/v1/run-questions/{item}/{run}/{turn}/answer",
            post(routes::run_questions::answer),
        )
        .route("/v1/items/{id}/notes", post(routes::notes::add))
        .route(
            "/v1/items/{id}/notes/{note}",
            patch(routes::notes::change).delete(routes::notes::remove),
        )
        .route(
            "/v1/items/{id}/notes/{note}/reactions/{reaction}",
            put(routes::notes::react).delete(routes::notes::take_reaction_back),
        )
        .route("/v1/items/{id}/files", get(routes::files::list))
        .route("/v1/items/{id}/files/{file}", delete(routes::files::remove))
        .route(
            "/v1/items/{id}/follow",
            put(routes::news::follow).delete(routes::news::unfollow),
        )
        .route("/v1/news", get(routes::news::list))
        .route("/v1/news/read", post(routes::news::read))
        .route(
            "/v1/labels",
            get(routes::labels::list)
                .put(routes::labels::save)
                .delete(routes::labels::delete),
        )
        .route("/v1/texts", get(routes::texts::list))
        .route(
            "/v1/texts/{name}",
            put(routes::texts::save).delete(routes::texts::forget),
        )
        .route("/v1/items/{id}/stage", post(routes::item_work::stage))
        .route("/v1/items/{id}/qa", post(routes::item_qa::tell))
        .route("/v1/items/{id}/drop", post(routes::item_work::drop))
        .route("/v1/items/{id}/publish", post(routes::item_work::publish))
        .route("/v1/items/{id}/evidence", post(routes::item_work::evidence))
        .route(
            "/v1/items/{id}/links",
            post(routes::item_work::link).delete(routes::item_work::unlink),
        )
        .route("/v1/items/{id}/history", get(routes::item_work::history))
        .route(
            "/v1/items/{id}/dependencies",
            post(routes::dependencies::add).delete(routes::dependencies::remove),
        )
        .route("/v1/items/{id}/claim", post(routes::claims::claim))
        .route(
            "/v1/items/{id}/claim-for-run",
            post(routes::claims::claim_for_run),
        )
        .route(
            "/v1/items/{id}/claim/take-on",
            post(routes::claims::take_on),
        )
        .route(
            "/v1/items/{id}/claim/pass-back",
            post(routes::claims::pass_back),
        )
        .route("/v1/runs/capabilities", get(routes::runs::capabilities))
        .route("/v1/runs/{run}", put(routes::runs::report))
        .route(
            "/v1/runs/{run}/steps",
            post(routes::run_steps::steps).layer(DefaultBodyLimit::max(IMPORT_BODY_LIMIT)),
        )
        .route(
            "/v1/runs/{run}/words",
            get(routes::run_words::waiting)
                .put(routes::run_words::say)
                .delete(routes::run_words::take_back),
        )
        .route(
            "/v1/runs/{run}/changes",
            put(routes::run_changes::tell).layer(DefaultBodyLimit::max(IMPORT_BODY_LIMIT)),
        )
        .route(
            "/v1/runs/{run}/asks/{ask}",
            put(routes::run_asks::answer).layer(DefaultBodyLimit::max(IMPORT_BODY_LIMIT)),
        )
        .route("/v1/runs/{run}/words/take", post(routes::run_words::take))
        .route("/v1/runs/{run}/words/heard", post(routes::run_words::heard))
        .route(
            "/v1/run-listeners/{checkout}",
            put(routes::run_listeners::listen).delete(routes::run_listeners::leave),
        )
        .route(
            "/v1/run-listeners/{checkout}/asks/{ask}",
            put(routes::run_setups::answer).layer(DefaultBodyLimit::max(IMPORT_BODY_LIMIT)),
        )
        .route("/v1/run-orders/{id}/take", post(routes::run_orders::take))
        .route("/v1/run-orders/{id}/end", post(routes::run_orders::end))
        .route("/v1/items/{id}/claim/narrow", post(routes::claims::narrow))
        .route("/v1/items/{id}/takeover", post(routes::claims::take_over))
        .route("/v1/items/{id}/release", post(routes::claims::release))
        .route(
            "/v1/items/{id}/release-owned",
            post(routes::claims::release_owned),
        )
        .route("/v1/items/{id}/done", post(routes::claims::done))
        .route("/v1/items/{id}/review", post(routes::review::start))
        .route("/v1/items/{id}/review/run", post(routes::review::start_run))
        .route(
            "/v1/items/{id}/review/run/settle",
            post(routes::review::settle_run),
        )
        .route("/v1/items/{id}/review/drop", post(routes::review::drop))
        .route(
            "/v1/items/{id}/footprint",
            put(routes::radar::footprint).layer(DefaultBodyLimit::max(IMPORT_BODY_LIMIT)),
        )
        .route(
            "/v1/prs/merged",
            post(routes::review::merged).layer(DefaultBodyLimit::max(IMPORT_BODY_LIMIT)),
        )
        .route("/v1/prs/closed", post(routes::review::closed))
        .route("/v1/prs/state", post(routes::reports::pr_state))
        .route("/v1/review-claims", get(routes::review::claims))
        .route("/v1/claims", get(routes::radar::claims))
        .route("/v1/pr-status", get(routes::review::status))
        .route("/v1/status", get(routes::status::status))
        .route("/v1/edit-check", post(routes::edit_check::check))
        .route("/v1/grants", post(routes::grants::grant))
        .route("/v1/grants/{id}", delete(routes::grants::revoke))
        .route("/v1/grant-requests", post(routes::grants::ask))
        .route(
            "/v1/threads",
            get(routes::threads::list).post(routes::threads::start),
        )
        .route(
            "/v1/threads/read",
            post(routes::threads::mark_read_together),
        )
        .route("/v1/threads/{id}", get(routes::threads::read))
        .route("/v1/threads/{id}/messages", post(routes::threads::post))
        .route("/v1/threads/{id}/read", post(routes::threads::mark_read))
        .route("/v1/inbox", get(routes::threads::inbox))
        .route("/v1/messages/{id}/ack", post(routes::messages::ack))
        .route("/v1/messages/{id}/deliver", post(routes::messages::deliver))
        .route("/v1/messages/{id}/status", get(routes::messages::status))
        .route("/v1/slots", get(routes::slots::list))
        .route("/v1/slots/{name}", get(routes::slots::get))
        .route("/v1/slots/{name}/take", post(routes::slots::take))
        .route("/v1/slots/{name}/release", post(routes::slots::release))
        .route("/v1/slots/{name}/leave", post(routes::slots::leave))
        .route("/v1/slots/{name}/heartbeat", post(routes::slots::heartbeat))
        .route("/v1/slots/{name}/takeover", post(routes::slots::take_over))
        .route(
            "/v1/slots/{name}/offer/deliver",
            post(routes::slots::deliver_offer),
        )
        .route(
            "/v1/slots/{name}/run-finished",
            post(routes::slots::run_finished),
        )
        .route("/v1/worktrees", get(routes::worktrees::list))
        .route("/v1/worktrees/take", post(routes::worktrees::take))
        .route("/v1/worktrees/release", post(routes::worktrees::release))
        .route("/v1/worktrees/beat", post(routes::worktrees::beat))
        .route("/v1/events", get(routes::events::list))
        .route("/v1/events/stream", get(routes::events::stream))
        .route("/v1/escalations", post(routes::escalations::escalate))
        .route(
            "/v1/proposals",
            get(routes::proposals::list).merge(
                post(routes::proposals::propose).layer(DefaultBodyLimit::max(IMPORT_BODY_LIMIT)),
            ),
        )
        .route(
            "/v1/candidates/{start}/proposal",
            get(routes::proposals::find),
        )
        .route(
            "/v1/proposals/{id}/approve",
            post(routes::proposals::approve),
        )
        .route(
            "/v1/proposals/{id}/decline",
            post(routes::proposals::decline),
        )
        .route(
            "/v1/proposals/{id}/withdraw",
            post(routes::proposals::withdraw),
        )
        .route(
            "/v1/proposals/{id}/publication/begin",
            post(routes::proposals::begin),
        )
        .route(
            "/v1/proposals/{id}/publication/beat",
            post(routes::proposals::beat),
        )
        .route(
            "/v1/proposals/{id}/publication/ask",
            post(routes::proposals::ask),
        )
        .route(
            "/v1/proposals/{id}/publication/record",
            post(routes::proposals::record),
        )
        .route(
            "/v1/proposals/{id}/publication/let-go",
            post(routes::proposals::let_go),
        )
        .route("/v1/feedback", post(routes::reports::feedback))
        .route("/v1/stats", get(routes::reports::stats))
        .route("/v1/admin/members", post(routes::admin::add_member))
        .route(
            "/v1/admin/members/{handle}",
            patch(routes::admin::change_role).delete(routes::admin::remove_member),
        )
        .route(
            "/v1/admin/members/{handle}/holdings",
            get(routes::admin::holdings),
        )
        .route(
            "/v1/admin/members/{handle}/tokens",
            post(routes::admin::rotate_token),
        )
        .route(
            "/v1/admin/invitations",
            get(routes::invitations::list).post(routes::invitations::make),
        )
        .route(
            "/v1/admin/invitations/{id}",
            delete(routes::invitations::withdraw),
        )
        .route(
            "/v1/admin/threads/{id}",
            delete(routes::admin::delete_thread),
        )
        .route(
            "/v1/admin/tokens/{prefix}",
            delete(routes::admin::revoke_token),
        )
        .route("/v1/admin/settings", put(routes::admin::apply_settings))
        .route("/v1/admin/project", patch(routes::project::change))
        .route("/v1/admin/project/keep", post(routes::project::keep))
        .route("/v1/projects", post(routes::project::make))
        .route(
            "/v1/admin/tracker/actions/{id}/retry",
            post(routes::tracker::retry),
        )
        .route(
            "/v1/admin/tracker/actions/{id}/cancel",
            post(routes::tracker::cancel),
        )
        .route(
            "/v1/admin/items/{id}/force-release",
            post(routes::admin::force_release),
        )
        .route(
            "/v1/admin/slots/{name}/force-release",
            post(routes::slots::force_release),
        )
        .route(
            "/v1/admin/worktrees/force-release",
            post(routes::worktrees::force_release),
        )
        .merge(ui::routes(state.clone()))
        .layer(DefaultBodyLimit::max(BODY_LIMIT));
    let files = Router::new()
        .route("/v1/items/{id}/files", post(routes::files::attach))
        .route("/v1/items/{id}/files/{file}", get(routes::files::open))
        .route("/v1/project/items.csv", get(routes::project_items::table))
        .route(
            "/v1/project/items.json",
            get(routes::project_items::document),
        )
        .route(
            "/v1/runs/{run}/pictures/{sha256}",
            put(routes::run_pictures::send),
        )
        .route(
            "/v1/runs/{run}/words/pictures/{key}",
            get(routes::word_pictures::open)
                .put(routes::word_pictures::send)
                .delete(routes::word_pictures::remove),
        )
        .merge(ui::files::routes(state.clone()));
    within(options.timeout, api)
        .merge(within(options.files.timeout, files))
        .fallback(no_route)
        .method_not_allowed_fallback(method_not_allowed)
        .with_state(state)
        .layer(middleware::from_fn_with_state(versions, versions::gate))
        .layer(SetResponseHeaderLayer::if_not_present(
            header::CACHE_CONTROL,
            HeaderValue::from_static("no-store"),
        ))
        .layer(
            TraceLayer::new_for_http()
                .make_span_with(|request: &Request<_>| {
                    tracing::info_span!(
                        "request",
                        method = %request.method(),
                        path = %request.uri().path(),
                    )
                })
                .on_response(DefaultOnResponse::new().level(Level::INFO)),
        )
        .layer(CatchPanicLayer::custom(panicked))
        .layer(middleware::from_fn(language::answer))
}

/// The routes, each request of theirs answered within `limit` and told its [`Deadline`].
fn within(limit: Duration, routes: Router<AppState>) -> Router<AppState> {
    routes.layer(
        ServiceBuilder::new()
            .map_request(move |mut request: Request<Body>| {
                request.extensions_mut().insert(Deadline::of(limit));
                request
            })
            .layer(HandleErrorLayer::new(timed_out))
            .layer(TimeoutLayer::new(limit)),
    )
}

async fn no_route() -> ApiError {
    ApiError::no_route()
}

async fn method_not_allowed() -> ApiError {
    ApiError::method_not_allowed()
}

async fn timed_out(error: tower::BoxError) -> ApiError {
    if error.is::<Elapsed>() {
        ApiError::timeout()
    } else {
        tracing::error!(error = %error, "a request failed in a layer");
        ApiError::internal()
    }
}

fn panicked(_: Box<dyn std::any::Any + Send + 'static>) -> Response {
    tracing::error!("a request handler panicked");
    ApiError::internal().into_response()
}
