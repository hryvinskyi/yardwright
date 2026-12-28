//! `POST /ui/items/{id}/takeover`: a person takes over another member's silent claim from its
//! inspector, with the reason the previous holder is told. The reason is optional: an empty field
//! has yw write the standing one, which says how long the claim showed no sign of work. A refusal
//! is shown in the frame of Claims.
//!
//! The take-over is made from the person's [browser session](crate::ui::web_session).
//!
//! The form names the page to return to, such as the claim with the list's filter. No value, or one
//! that is no page of this service ([`ReturnTo`]), returns to Claims, so the form can never send the
//! person elsewhere.

use axum::Form;
use axum::extract::rejection::{FormRejection, PathRejection};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::Deserialize;

use yw_app::use_cases::TakeOverInput;
use yw_domain::message::Body;

use crate::error::ApiError;
use crate::fields::{item_in_path, parse_unless_blank};
use crate::http::AppState;
use crate::ui::notice::{Problem, notice, refused};
use crate::ui::render::see_other;
use crate::ui::return_to::ReturnTo;
use crate::ui::screen::Screen;
use crate::ui::session::{PageSession, UiSession};
use crate::ui::signed_page;
use crate::ui::web_session::browser_session;

/// The fields of the take-over form.
#[derive(Deserialize)]
pub struct TakeOverForm {
    csrf: Option<String>,
    reason: Option<String>,
    back: Option<String>,
}

/// The page a form that names no page of this service returns to.
const CLAIMS: &str = "/ui/claims";

/// The page a take-over form returns to: the one it names, and Claims when it names none.
fn back_to(back: Option<&str>) -> String {
    back.and_then(ReturnTo::parse)
        .map_or_else(|| CLAIMS.to_owned(), |page| page.as_str().to_owned())
}

/// Takes over the claim and returns to the page the form was on. A refusal — the claim is live
/// again, an area is held, the item is closed — is shown with the service's reason.
pub async fn take_over(
    State(state): State<AppState>,
    PageSession(session): PageSession,
    path: Result<Path<String>, PathRejection>,
    form: Result<Form<TakeOverForm>, FormRejection>,
) -> Response {
    let form = form.ok().map(|Form(form)| form);
    let back = back_to(form.as_ref().and_then(|form| form.back.as_deref()));
    let back = back.as_str();
    if !session.accepts(form.as_ref().and_then(|form| form.csrf.as_deref())) {
        return notice(
            &state,
            &session,
            StatusCode::FORBIDDEN,
            Problem::FormExpired,
            Screen::Claims,
            back,
        )
        .await;
    }
    let made = async {
        let item = path
            .map_err(ApiError::from)
            .and_then(|Path(id)| item_in_path(&id))?;
        let written = form.and_then(|form| form.reason);
        let reason = parse_unless_blank("reason", written.as_deref(), Body::parse)?;
        take(&state, &session, item, reason).await
    }
    .await;
    match made {
        Ok(()) => signed_page(&session, see_other(back)),
        Err(error) => refused(&state, &session, &error, Screen::Claims, back).await,
    }
}

/// Makes the take-over from the person's browser session.
async fn take(
    state: &AppState,
    session: &UiSession,
    item: yw_domain::ids::ItemId,
    reason: Option<Body>,
) -> Result<(), ApiError> {
    let actor = session.actor();
    let browser = browser_session(state, actor).await?;
    state
        .app
        .take_over
        .execute(
            actor,
            TakeOverInput {
                item,
                session: browser,
                areas: Vec::new(),
                reason,
                kind: None,
            },
        )
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_form_returns_to_the_page_it_names_or_to_claims() {
        assert_eq!(back_to(None), "/ui/claims");
        assert_eq!(back_to(Some("https://example.com/")), "/ui/claims");
        assert_eq!(
            back_to(Some("/ui/claims/7?filter=silent&who=bob")),
            "/ui/claims/7?filter=silent&who=bob"
        );
        assert_eq!(back_to(Some("/ui/")), "/ui/");
    }
}
