//! `PATCH /v1/admin/project`, `POST /v1/admin/project/keep` and `POST /v1/projects`: how the caller's
//! project looks, taking its deletion back, and making another project on the same server. Every route
//! refuses a caller who is no admin before it reads the request.

use axum::Json;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::http::StatusCode;
use axum::response::Response;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use yw_app::actor::Actor;
use yw_app::records::ToldClosed;
use yw_app::token::SecretToken;
use yw_app::use_cases::{ChangeProjectInput, NewProjectInput};
use yw_domain::colour::Colour;
use yw_domain::handle::Handle;
use yw_domain::project::{ProjectLook, ProjectName, ProjectSlug};

use crate::auth::Authed;
use crate::error::ApiError;
use crate::fields::{nullable, parse, parse_required, parse_unless_blank, required};
use crate::http::AppState;
use crate::views::reply;

/// How a project looks.
#[derive(Debug, Serialize)]
pub struct LookView {
    /// Its name; `null` when it was given none, and is called by its slug.
    name: Option<ProjectName>,
    colour: Colour,
}

impl LookView {
    /// The view of a look.
    pub fn of(look: ProjectLook) -> Self {
        Self {
            name: look.name,
            colour: look.colour,
        }
    }
}

/// When a project is erased, and who asked for it.
#[derive(Debug, Serialize)]
pub struct EndsView {
    #[serde(serialize_with = "time::serde::rfc3339::serialize")]
    at: OffsetDateTime,
    /// The admin; `null` for the service's operator.
    by: Option<Handle>,
}

impl EndsView {
    /// The view of an end asked for by `by`.
    pub const fn new(at: OffsetDateTime, by: Option<Handle>) -> Self {
        Self { at, by }
    }
}

/// Why a project takes no changes.
#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ClosedView {
    /// It moved to another server.
    Moved {
        /// The address of that server, when the operator gave it.
        to: Option<String>,
    },
    /// It is to be deleted.
    Ends(EndsView),
}

impl ClosedView {
    /// The view of why a project is closed.
    pub fn of(closed: ToldClosed) -> Self {
        match closed {
            ToldClosed::Moved(moved) => Self::Moved {
                to: moved.to.map(|address| address.as_str().to_owned()),
            },
            ToldClosed::Ends { at, by } => Self::Ends(EndsView::new(at, by)),
        }
    }
}

#[derive(Serialize)]
struct ClosedAnswer {
    /// `null` when the project takes changes.
    closed: Option<ClosedView>,
}

/// Answers whether the caller's project takes changes now, and why not when it takes none.
///
/// # Errors
/// The answer for the use case's failure.
pub async fn answer_closed(state: &AppState, actor: &Actor) -> Result<Response, ApiError> {
    let me = state.app.me.execute(actor).await?;
    let closed = me.closed.map(ClosedView::of);
    Ok(reply(StatusCode::OK, &ClosedAnswer { closed }))
}

/// A look in a body: both of its parts, the name as text or `null`.
#[derive(Deserialize)]
struct LookFields {
    #[serde(default, deserialize_with = "nullable")]
    name: Option<Option<String>>,
    colour: Option<String>,
}

impl LookFields {
    /// The look, its fields named after `within` in a refusal.
    fn read(self, within: &str) -> Result<ProjectLook, ApiError> {
        let (name_field, colour_field) = (format!("{within}name"), format!("{within}colour"));
        let name = required(&name_field, self.name)?;
        Ok(ProjectLook {
            name: parse_unless_blank(&name_field, name.as_deref(), ProjectName::parse)?,
            colour: parse_required(&colour_field, self.colour.as_deref(), Colour::parse)?,
        })
    }
}

/// The body of `PATCH /v1/admin/project`.
#[derive(Deserialize)]
pub struct LookBody {
    #[serde(flatten)]
    to: LookFields,
    was: Option<LookFields>,
}

/// Gives the caller's project the name and the colour of the body, and answers them. `was` is the look
/// the caller saw it have; a `name` of `null`, or a blank one, leaves it called by its slug.
///
/// # Errors
/// `forbidden` unless the caller is an admin; `invalid_request` for a missing or invalid field;
/// `project_changed_meanwhile` (`409`) when it does not look as `was` says, with how it looks `now`.
pub async fn change(
    State(state): State<AppState>,
    Authed(actor): Authed,
    body: Result<Json<LookBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    actor.require_admin()?;
    let Json(body) = body?;
    let input = ChangeProjectInput {
        to: body.to.read("")?,
        was: required("was", body.was)?.read("was.")?,
    };
    let look = state.app.change_project.execute(&actor, input).await?;
    Ok(reply(StatusCode::OK, &LookView::of(look)))
}

/// Takes the deletion of the caller's project back, and answers whether it takes changes then. One that
/// nobody asked to delete stays as it is.
///
/// # Errors
/// `forbidden` unless the caller is an admin; `project_being_erased` (`409`) when its erasing began.
pub async fn keep(
    State(state): State<AppState>,
    Authed(actor): Authed,
) -> Result<Response, ApiError> {
    actor.require_admin()?;
    state.app.end_project.keep(&actor).await?;
    answer_closed(&state, &actor).await
}

/// The body of `POST /v1/projects`.
#[derive(Deserialize)]
pub struct NewProjectBody {
    slug: Option<String>,
    name: Option<String>,
    colour: Option<String>,
    key: Option<String>,
}

impl NewProjectBody {
    fn read(self) -> Result<NewProjectInput, ApiError> {
        let colour = self.colour.as_deref();
        let colour = colour.map(|text| parse("colour", text, Colour::parse));
        Ok(NewProjectInput {
            slug: parse_required("slug", self.slug.as_deref(), ProjectSlug::parse)?,
            look: ProjectLook {
                name: parse_unless_blank("name", self.name.as_deref(), ProjectName::parse)?,
                colour: colour.transpose()?.unwrap_or_default(),
            },
            key: parse_required("key", self.key.as_deref(), SecretToken::parse)?,
        })
    }
}

/// A project just made. The token is shown in this answer only; the service keeps its hash.
#[derive(Serialize)]
struct MadeProjectAnswer {
    slug: ProjectSlug,
    token: String,
}

/// Makes a project on this server, whose first admin the caller is, and answers `201` with their token
/// for it. `key` is a secret of the caller in the shape of a token: the same request sent again within
/// ten minutes makes no second project, and answers another token in place of the first.
///
/// # Errors
/// `forbidden` unless the caller is an admin, and on a server where only the operator makes projects;
/// `invalid_request` for a missing or invalid field; `project_exists` (`409`) for a slug that is taken.
/// A body that cannot be read is refused without a word of it in the log, because it may hold the key.
pub async fn make(
    State(state): State<AppState>,
    Authed(actor): Authed,
    body: Result<Json<NewProjectBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    actor.require_admin()?;
    let Json(body) = body.map_err(|rejection| ApiError::unread_body(&rejection))?;
    let new = &state.app.new_project;
    let made = new
        .execute(&actor, state.new_projects, body.read()?)
        .await?;
    let answer = MadeProjectAnswer {
        slug: made.project.slug,
        token: made.token.expose().to_owned(),
    };
    Ok(reply(StatusCode::CREATED, &answer))
}
