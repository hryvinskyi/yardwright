//! The HTTP router: every route, the API's and the browser pages', and the layers around them.
//!
//! Every answer carries `Cache-Control: no-store` unless its handler set its own, so a cache in
//! front never keeps one. A request body is read up to [`BODY_LIMIT`]; a request is answered within
//! the configured timeout or refused with `timeout` — for the event stream, the time until its
//! answer starts, not the stream that follows. The routes that carry a file's content stand apart:
//! they read as much as one file holds and have a longer time of their own ([`FileTrafficOptions`]).
//! So does the route that takes the packs of a code graph ([`PACK_TIMEOUT`]).
//! The log line of a request says how it was answered and how long that took. The method and the path are
//! on its span, which the log does not print; no header is in either.
//!
//! [`FileTrafficOptions`]: crate::file_traffic::FileTrafficOptions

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

use yw_app::use_cases::UseCases;
use yw_search::SearchItems;

use crate::code_graphs::PACK_TIMEOUT;
use crate::deadline::Deadline;
use crate::error::ApiError;
use crate::routes;
use crate::stream::EventStreams;
use crate::ui::{self, language};
use crate::versions::{self, VERSION_ROUTE};

pub use crate::state::{AppState, HttpOptions, REQUEST_TIMEOUT};

/// The largest request body read, in bytes. A message of 16 KiB grows on the wire — JSON escapes a
/// control character to six bytes, a form percent-encodes a non-ASCII byte to three — and still
/// fits with the other fields.
pub const BODY_LIMIT: usize = 128 * 1024;

/// The largest body of an importer's batch, in bytes: room for the most items a batch may report,
/// each with a long title, its hints and its blockers.
pub const IMPORT_BODY_LIMIT: usize = 2 * 1024 * 1024;

/// The largest body of a change of paragraphs, in bytes: room for the longest note, whose quotes and ends of
/// lines JSON writes in two bytes each.
pub const NOTE_BODY_LIMIT: usize = 2 * 1024 * 1024;

/// The largest body that puts a text onto a document again, in bytes: room for two of the longest notes, the one
/// that is sent and the one that it was made from.
pub const REJOIN_BODY_LIMIT: usize = 4 * 1024 * 1024;

/// The router over these use cases and this search, its event streams woken and ended through
/// `streams`.
pub fn router(
    app: Arc<UseCases>,
    search: Arc<SearchItems>,
    streams: EventStreams,
    options: HttpOptions,
) -> Router {
    let timeout = options.timeout;
    let files_timeout = options.files.timeout;
    let state = AppState::new(app, search, streams, options);
    let versions = state.versions.clone();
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
        .route("/v1/proposals/live", get(routes::proposals::live))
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
        .route("/v1/code", get(routes::code::catalogue))
        .route(
            "/v1/code/{repo}/publications",
            post(routes::code::publications::begin),
        )
        .route(
            "/v1/code/{repo}/publications/{id}",
            delete(routes::code::publications::abandon),
        )
        .route(
            "/v1/code/{repo}/publications/{id}/missing",
            get(routes::code::publications::missing),
        )
        .route(
            "/v1/code/{repo}/publications/{id}/publish",
            post(routes::code::publications::publish),
        )
        .route("/v1/code/{repo}/targets/back", post(routes::code::go_back))
        .route(
            "/v1/code/{repo}/explore",
            get(routes::code::questions::explore),
        )
        .route(
            "/v1/code/{repo}/impact",
            get(routes::code::questions::impact),
        )
        .route(
            "/v1/code/{repo}/type",
            get(routes::code::questions::type_at),
        )
        .route(
            "/v1/code/{repo}/snapshots/{digest}",
            get(routes::code::packs::manifest),
        )
        .route(
            "/v1/code/{repo}/snapshots/{digest}/packs/{kind}",
            get(routes::code::packs::give),
        )
        .route("/v1/knowledge/documents", get(routes::documents::list))
        .route("/v1/knowledge/document", get(routes::documents::facts))
        .route(
            "/v1/knowledge/document/paragraphs",
            get(routes::documents::paragraphs),
        )
        .route(
            "/v1/knowledge/document/history",
            get(routes::documents::history),
        )
        .route(
            "/v1/knowledge/document/edit",
            post(routes::documents::changes::edit).layer(DefaultBodyLimit::max(NOTE_BODY_LIMIT)),
        )
        .route(
            "/v1/knowledge/document/move",
            post(routes::documents::changes::relocate),
        )
        .route(
            "/v1/knowledge/document/remove",
            post(routes::documents::changes::remove),
        )
        .route(
            "/v1/knowledge/document/restore",
            post(routes::documents::changes::restore),
        )
        .route(
            "/v1/knowledge/document/erase",
            post(routes::documents::changes::erase),
        )
        .route(
            "/v1/knowledge/document/related",
            get(routes::documents::finding::related),
        )
        .route(
            "/v1/knowledge/search",
            get(routes::documents::finding::search),
        )
        .route("/v1/live", get(routes::live::connect))
        .route("/v1/live/ticket", post(routes::live::ticket))
        .route("/v1/knowledge/conflicts", get(routes::documents::conflicts))
        .route(
            "/v1/knowledge/conflicts/{id}/settle",
            post(routes::documents::changes::settle),
        )
        .merge(ui::routes(state.clone()))
        .layer(DefaultBodyLimit::max(BODY_LIMIT));
    let files = Router::new()
        .route("/v1/items/{id}/files", post(routes::files::attach))
        .route("/v1/items/{id}/files/{file}", get(routes::files::open))
        .route(
            "/v1/knowledge/document",
            put(routes::documents::changes::write),
        )
        .route(
            "/v1/knowledge/document/rejoin",
            post(routes::documents::changes::rejoin)
                .layer(DefaultBodyLimit::max(REJOIN_BODY_LIMIT)),
        )
        .route(
            "/v1/knowledge/document/content",
            get(routes::documents::content),
        )
        .route(
            "/v1/knowledge/conflicts/{id}/content",
            get(routes::documents::edition),
        )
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
    let packs = Router::new().route(
        "/v1/code/{repo}/publications/{id}/packs/{digest}",
        put(routes::code::packs::take),
    );
    within(timeout, api)
        .merge(within(files_timeout, files))
        .merge(within(PACK_TIMEOUT, packs))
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
