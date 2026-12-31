//! `POST /ui/candidates/{number}/approve`, `…/decline`, `…/withdraw` and `…/give-up`: what somebody decides
//! on a proposal in the forms beside it. Each leads back to that proposal, also from a refusal.
//!
//! To take a proposal back and to give its publication up are two addresses. A page may stand open for hours,
//! and whoever read on it that nothing was published yet did not read what giving a publication up brings: the
//! first refuses once it began. For the same reason the second sends what the page knew of what was done
//! outside, and refuses when more happened since.

use axum::Form;
use axum::extract::rejection::{FormRejection, PathRejection};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::Deserialize;

use yw_app::use_cases::DecidedProposal;
use yw_domain::ids::ProposalId;
use yw_domain::proposal::{DoneOutside, ProposalWords, Withdrawal};

use super::list::Showing;
use crate::error::ApiError;
use crate::fields::{parse, parse_required, parse_unless_blank, proposal_in_path};
use crate::http::AppState;
use crate::ui::notice::{Problem, notice, refused};
use crate::ui::render::see_other;
use crate::ui::screen::Screen;
use crate::ui::session::{PageSession, UiSession};
use crate::ui::signed_page;

const SCREEN: Screen = Screen::Candidates;

/// The fields of the forms.
#[derive(Default, Deserialize)]
pub struct DecisionForm {
    csrf: Option<String>,
    why: Option<String>,
    /// What the page knew of what was done outside, as JSON.
    outside: Option<String>,
    /// `1` when the list beside the form showed as many of those that closed as the server lists.
    all: Option<String>,
}

impl DecisionForm {
    /// The words of whoever decides, with the ends of their lines as one character each: a browser sends two,
    /// and the first is a control character.
    fn why(&self) -> Option<String> {
        self.why.as_ref().map(|why| why.replace("\r\n", "\n"))
    }

    fn outside(&self) -> Result<Option<DoneOutside>, ApiError> {
        let read = |text: &str| {
            serde_json::from_str(text).map_err(|_| "it is what the page knew of the publication")
        };
        let outside = self.outside.as_deref();
        outside.map(|text| parse("outside", text, read)).transpose()
    }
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
    let approval = async |id, _: &DecisionForm| Ok(proposals.approve(session.actor(), id).await?);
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
    let refusal = async |id, form: &DecisionForm| {
        let why = parse_required("why", form.why().as_deref(), ProposalWords::parse)?;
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
    let withdrawal = async |id, form: &DecisionForm| {
        let withdrawal = Withdrawal {
            why: parse_unless_blank("why", form.why().as_deref(), ProposalWords::parse)?,
            outside: None,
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
    let withdrawal = async |id, form: &DecisionForm| {
        let why = parse_required("why", form.why().as_deref(), ProposalWords::parse)?;
        let withdrawal = Withdrawal {
            why: Some(why),
            outside: form.outside()?,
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
    decision: impl AsyncFnOnce(ProposalId, &DecisionForm) -> Result<DecidedProposal, ApiError>,
) -> Response {
    let form = form.map(|Form(form)| form).unwrap_or_default();
    if !session.accepts(form.csrf.as_deref()) {
        let (status, problem) = (StatusCode::FORBIDDEN, Problem::FormExpired);
        return notice(state, session, status, problem, SCREEN, SCREEN.path()).await;
    }
    let id = path
        .map_err(ApiError::from)
        .and_then(|Path(segment)| proposal_in_path(&segment));
    let current = id.as_ref().ok().copied();
    let is_all = form.all.as_deref() == Some("1");
    let back = Showing { is_all, current }.address(current);
    let decided = match id {
        Ok(id) => decision(id, &form).await,
        Err(error) => Err(error),
    };
    match decided {
        Ok(_) => signed_page(session, see_other(&back)),
        Err(error) => refused(state, session, &error, SCREEN, &back).await,
    }
}
