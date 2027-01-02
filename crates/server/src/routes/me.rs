//! `GET /v1/me`: the caller, their project, and its settings.

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;
use serde::Serialize;
use time::OffsetDateTime;

use yw_app::records::{Moved, ToldClosed};
use yw_domain::project::ProjectSlug;
use yw_domain::repo::{RemoteUrl, RepoId};
use yw_domain::settings::SettingsDocument;

use crate::auth::Authed;
use crate::error::ApiError;
use crate::http::AppState;
use crate::routes::project::{EndsView, LookView};
use crate::versions::ClientReads;
use crate::views::{MemberView, reply};

#[derive(Serialize)]
struct MeAnswer {
    member: MemberView,
    project: ProjectView,
    repos: Vec<RepoView>,
    settings: SettingsDocument,
    /// Whether the routes of `/v1/knowledge` serve the project.
    keeps_documents: bool,
}

#[derive(Serialize)]
struct ProjectView {
    slug: ProjectSlug,
    #[serde(flatten)]
    look: LookView,
    #[serde(skip_serializing_if = "Option::is_none")]
    moved: Option<MovedView>,
    /// That it is to be deleted. A project that moved is told as moved alone.
    #[serde(skip_serializing_if = "Option::is_none")]
    ends: Option<EndsView>,
}

/// That the project moved to another server, and where when the operator said so.
#[derive(Serialize)]
struct MovedView {
    #[serde(serialize_with = "time::serde::rfc3339::serialize")]
    at: OffsetDateTime,
    #[serde(skip_serializing_if = "Option::is_none")]
    to: Option<String>,
}

/// A repository a checkout's configuration may name; the one repository of a project that lists
/// none has no remote.
#[derive(Serialize)]
struct RepoView {
    id: RepoId,
    remote: Option<RemoteUrl>,
}

/// Answers who the caller is: their member record, their project's slug, how it looks and whether it
/// takes changes, the repositories a checkout may name, and the settings in their normal form, which
/// parse back to the same settings, as far as the caller's client can read them. A client asks this to
/// sign in, so it is noted that one of the caller did; that it could not be noted is nothing to them.
///
/// # Errors
/// The answer for the use case's failure.
pub async fn me(
    State(state): State<AppState>,
    Authed(actor): Authed,
    reads: ClientReads,
) -> Result<Response, ApiError> {
    let view = state.app.me.execute(&actor).await?;
    if let Err(error) = state.app.first_steps.client_signed_in(&actor).await {
        tracing::warn!(code = error.code(), error = ?error, "a sign-in could not be noted");
    }
    let (moved, ends) = match view.closed {
        None => (None, None),
        Some(ToldClosed::Moved(Moved { at, to })) => {
            let to = to.map(|address| address.as_str().to_owned());
            (Some(MovedView { at, to }), None)
        }
        Some(ToldClosed::Ends { at, by }) => (None, Some(EndsView::new(at, by))),
    };
    let answer = MeAnswer {
        member: MemberView::of(&view.member),
        project: ProjectView {
            slug: view.project.slug,
            look: LookView::of(view.project.look),
            moved,
            ends,
        },
        repos: view
            .settings
            .repos()
            .iter()
            .map(|repo| RepoView {
                id: repo.id.clone(),
                remote: repo.remote.clone(),
            })
            .collect(),
        settings: reads.settings(&view.settings),
        keeps_documents: state.trial_knowledge && view.settings.knowledge().enabled,
    };
    Ok(reply(StatusCode::OK, &answer))
}
