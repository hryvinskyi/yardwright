//! `POST /ui/candidates/{number}/approve`, `…/decline`, `…/withdraw` and `…/give-up`: what somebody decides
//! on a proposal in the forms beside it. Each leads back to that proposal, also from a refusal.
//!
//! To take a proposal back and to give its publication up are two addresses. A page may stand open for hours,
//! and whoever read on it that nothing was published yet did not read what giving a publication up brings: the
//! first refuses once it began.

use axum::Form;
use axum::extract::rejection::{FormRejection, PathRejection};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::Deserialize;

use yw_app::use_cases::DecidedProposal;
use yw_domain::ids::ProposalId;
use yw_domain::proposal::{ProposalWords, Withdrawal};

use super::list::address_of;
use crate::error::ApiError;
use crate::fields::{parse_required, parse_unless_blank, proposal_in_path};
use crate::http::AppState;
use crate::ui::notice::{Problem, notice, refused};
use crate::ui::render::see_other;
use crate::ui::screen::Screen;
use crate::ui::session::{PageSession, UiSession};
use crate::ui::signed_page;

const SCREEN: Screen = Screen::Candidates;

/// The fields of the forms.
#[derive(Deserialize)]
pub struct DecisionForm {
    csrf: Option<String>,
    why: Option<String>,
}

type SentPath = Result<Path<String>, PathRejection>;
type SentForm = Result<Form<DecisionForm>, FormRejection>;

/// Approves the proposal.
pub async fn approve(
    State(state): State<AppState>,
    PageSession(session): PageSession,
    path: SentPath,
    form: SentForm,
) -> Response {
    let proposals = &state.app.proposals;
    let approval = async |id, _: Option<&str>| Ok(proposals.approve(session.actor(), id).await?);
    decide(&state, &session, path, form, approval).await
}

/// Declines the proposal, which takes words.
pub async fn decline(
    State(state): State<AppState>,
    PageSession(session): PageSession,
    path: SentPath,
    form: SentForm,
) -> Response {
    let proposals = &state.app.proposals;
    let refusal = async |id, why: Option<&str>| {
        let why = parse_required("why", why, ProposalWords::parse)?;
        Ok(proposals.decline(session.actor(), id, why).await?)
    };
    decide(&state, &session, path, form, refusal).await
}

/// Takes the proposal back while its publication did not begin.
pub async fn withdraw(
    State(state): State<AppState>,
    PageSession(session): PageSession,
    path: SentPath,
    form: SentForm,
) -> Response {
    let withdrawal = async |id, why: Option<&str>| {
        let withdrawal = Withdrawal {
            why: parse_unless_blank("why", why, ProposalWords::parse)?,
            also_begun: false,
        };
        let proposals = &state.app.proposals;
        Ok(proposals.withdraw(session.actor(), id, withdrawal).await?)
    };
    decide(&state, &session, path, form, withdrawal).await
}

/// Gives up the publication of the proposal, which takes words and closes it.
pub async fn give_up(
    State(state): State<AppState>,
    PageSession(session): PageSession,
    path: SentPath,
    form: SentForm,
) -> Response {
    let withdrawal = async |id, why: Option<&str>| {
        let withdrawal = Withdrawal {
            why: Some(parse_required("why", why, ProposalWords::parse)?),
            also_begun: true,
        };
        let proposals = &state.app.proposals;
        Ok(proposals.withdraw(session.actor(), id, withdrawal).await?)
    };
    decide(&state, &session, path, form, withdrawal).await
}

/// Lets the `decision` be taken on the proposal of the address, with the words of the form, when the form was
/// sent from a page of this session.
async fn decide(
    state: &AppState,
    session: &UiSession,
    path: SentPath,
    form: SentForm,
    decision: impl AsyncFnOnce(ProposalId, Option<&str>) -> Result<DecidedProposal, ApiError>,
) -> Response {
    let form = form.ok().map(|Form(form)| form);
    if !session.accepts(form.as_ref().and_then(|form| form.csrf.as_deref())) {
        let (status, problem) = (StatusCode::FORBIDDEN, Problem::FormExpired);
        return notice(state, session, status, problem, SCREEN, SCREEN.path()).await;
    }
    // A browser sends the end of a line as two characters, and the first is a control character.
    let why = form.and_then(|form| form.why);
    let why = why.map(|why| why.replace("\r\n", "\n"));
    let id = path
        .map_err(ApiError::from)
        .and_then(|Path(segment)| proposal_in_path(&segment));
    let back = id
        .as_ref()
        .map_or_else(|_| SCREEN.path().to_owned(), |id| address_of(*id));
    let decided = match id {
        Ok(id) => decision(id, why.as_deref()).await,
        Err(error) => Err(error),
    };
    match decided {
        Ok(_) => signed_page(session, see_other(&back)),
        Err(error) => refused(state, session, &error, SCREEN, &back).await,
    }
}
