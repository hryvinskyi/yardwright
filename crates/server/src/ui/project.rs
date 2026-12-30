//! `GET /ui/project`, `GET /ui/api/project`, `GET /ui/api/project/ending` and
//! `POST /ui/api/project/end`: the project as its own page shows it, and its deletion.
//!
//! A deletion begins in a signed-in browser or on the server's own command line, and nowhere else: the
//! token of an admin lies in files that agents read. Taking it back has a route under `/v1` too.

use askama::Template;
use axum::Json;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::http::StatusCode;
use axum::response::Response;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use yw_app::records::MemberRecord;
use yw_app::use_cases::NewProjects;
use yw_domain::member::Role;
use yw_domain::project::{Ends, ProjectSlug};

use crate::auth::Authed;
use crate::error::ApiError;
use crate::fields::parse_required;
use crate::http::AppState;
use crate::routes::invitations::{InvitationView, invitations_of};
use crate::routes::project::{ClosedView, LookView, answer_closed};
use crate::ui::render::html;
use crate::ui::screen::Screen;
use crate::ui::session::PageSession;
use crate::ui::shell::{self, Here, ShellView};
use crate::ui::signed_page;
use crate::views::{MemberView, reply};

/// The page of the project.
#[derive(Template)]
#[template(path = "screens/project.html")]
struct ProjectPage {
    shell: ShellView,
}

/// `GET /ui/project`: the page, which a script draws.
///
/// # Errors
/// The answer for a use case's failure.
pub async fn page(
    State(state): State<AppState>,
    PageSession(session): PageSession,
    here: Here,
) -> Result<Response, ApiError> {
    let (shell, _, _) = shell::load(&state, &session, Screen::Project, &here).await?;
    Ok(signed_page(
        &session,
        html(StatusCode::OK, &ProjectPage { shell }),
    ))
}

/// Somebody in the project, or an integration of it.
#[derive(Serialize)]
struct PresentView {
    #[serde(flatten)]
    member: MemberView,
    #[serde(serialize_with = "time::serde::rfc3339::serialize")]
    since: OffsetDateTime,
}

impl PresentView {
    fn of(member: &MemberRecord) -> Self {
        Self {
            member: MemberView::of(member),
            since: member.created_at,
        }
    }
}

/// What the viewer may do beyond reading the page.
#[derive(Serialize)]
struct MayView {
    administer: bool,
    make_projects: bool,
}

/// The answer of `GET /ui/api/project`.
#[derive(Serialize)]
struct ProjectAnswer {
    slug: ProjectSlug,
    #[serde(flatten)]
    look: LookView,
    /// The viewer's role.
    role: Role,
    members: Vec<PresentView>,
    integrations: Vec<PresentView>,
    /// Why nobody changes it; `null` while they may.
    closed: Option<ClosedView>,
    may: MayView,
    /// Whether an invitation can go out by mail.
    has_mail: bool,
    /// Only for an admin; `null` for everybody else.
    invitations: Option<Vec<InvitationView>>,
}

/// Answers the caller's project as its page draws it.
///
/// # Errors
/// `forbidden` for an integration.
pub async fn read(
    State(state): State<AppState>,
    Authed(actor): Authed,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let me = state.app.me.execute(&actor).await?;
    let present = state.app.list_members.execute(&actor).await?;
    let (people, integrations): (Vec<_>, Vec<_>) =
        present.iter().partition(|member| member.role.is_person());
    let views = |members: Vec<&MemberRecord>| members.into_iter().map(PresentView::of).collect();
    let administers = actor.role == Role::Admin;
    let answer = ProjectAnswer {
        slug: me.project.slug,
        look: LookView::of(me.project.look),
        role: actor.role,
        members: views(people),
        integrations: views(integrations),
        closed: me.closed.map(ClosedView::of),
        may: MayView {
            administer: administers,
            make_projects: administers && state.new_projects == NewProjects::Admins,
        },
        has_mail: state.app.invitations.sends_mail(),
        invitations: if administers {
            Some(invitations_of(&state, &actor).await?)
        } else {
            None
        },
    };
    Ok(reply(StatusCode::OK, &answer))
}

/// What goes with the project, in numbers, and how long it can still be kept.
#[derive(Serialize)]
struct EndingAnswer {
    people: usize,
    items: u64,
    runs_at_work: usize,
    /// Writes to the outside tracker that were not made yet.
    unsent_writes: u64,
    days: i64,
}

/// Answers what whoever deletes the project is told first.
///
/// # Errors
/// `forbidden` unless the caller is an admin.
pub async fn ending(
    State(state): State<AppState>,
    Authed(actor): Authed,
) -> Result<Response, ApiError> {
    let stake = state.app.ending_facts.execute(&actor).await?;
    let answer = EndingAnswer {
        people: stake.people,
        items: stake.items,
        runs_at_work: stake.runs_at_work,
        unsent_writes: stake.unsent_writes,
        days: Ends::LASTS.whole_days(),
    };
    Ok(reply(StatusCode::OK, &answer))
}

/// The body of `POST /ui/api/project/end`.
#[derive(Deserialize)]
pub struct EndBody {
    slug: Option<String>,
}

/// Begins the deletion of the caller's project: from now on it can only be read, and once its time runs
/// out it is erased. `slug` is what the admin typed to say which project they mean. Answers when it
/// ends; one that is to be deleted already keeps its time.
///
/// # Errors
/// `forbidden` unless the caller is an admin; `invalid_request` for a slug that can be none;
/// `slug_differs` (`409`) for one that is not the project's own.
pub async fn end(
    State(state): State<AppState>,
    Authed(actor): Authed,
    body: Result<Json<EndBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    actor.require_admin()?;
    let Json(body) = body?;
    let slug = parse_required("slug", body.slug.as_deref(), ProjectSlug::parse)?;
    state.app.end_project.begin(&actor, &slug).await?;
    answer_closed(&state, &actor).await
}
