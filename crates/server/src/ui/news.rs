//! `POST /ui/news/read`: marks news as read, pieces of it or all of it up to one, and shows the News
//! tab of Inbox again.

use axum::Form;
use axum::extract::State;
use axum::extract::rejection::FormRejection;
use axum::http::StatusCode;
use axum::response::Response;
use serde::Deserialize;

use crate::error::ApiError;
use crate::fields::{event_in_body, parse};
use crate::http::AppState;
use crate::routes::news::news_events;
use crate::ui::inbox::news_address;
use crate::ui::notice::{Problem, notice, refused};
use crate::ui::render::see_other;
use crate::ui::screen::Screen;
use crate::ui::session::{PageSession, UiSession};
use crate::ui::signed_page;

/// The fields of the forms that mark news as read: `events` for pieces of it, their ids with a comma
/// between them, else `through` for everything up to that event; `q` is the text the list was
/// narrowed to.
#[derive(Default, Deserialize)]
pub struct ReadForm {
    csrf: Option<String>,
    events: Option<String>,
    through: Option<String>,
    q: Option<String>,
}

/// Marks the news a form names as read. What is read already stays read.
pub async fn read(
    State(state): State<AppState>,
    PageSession(session): PageSession,
    form: Result<Form<ReadForm>, FormRejection>,
) -> Response {
    let form = form.map(|Form(form)| form).unwrap_or_default();
    let back = news_address(form.q.clone());
    if !session.accepts(form.csrf.as_deref()) {
        return notice(
            &state,
            &session,
            StatusCode::FORBIDDEN,
            Problem::FormExpired,
            Screen::Inbox,
            &back,
        )
        .await;
    }
    match mark(&state, &session, &form).await {
        Ok(()) => signed_page(&session, see_other(&back)),
        Err(error) => refused(&state, &session, &error, Screen::Inbox, &back).await,
    }
}

async fn mark(state: &AppState, session: &UiSession, form: &ReadForm) -> Result<(), ApiError> {
    let actor = session.actor();
    let news = &state.app.news;
    if let Some(events) = form.events.as_deref() {
        let events = news_events(events.split(',').collect(), |event| {
            parse("events", event, str::parse::<u64>)
        })?;
        return Ok(news.open(actor, events).await?);
    }
    let through = form.through.as_deref().unwrap_or_default();
    let through = event_in_body("through", parse("through", through, str::parse::<u64>)?)?;
    Ok(news.read_through(actor, through).await?)
}
