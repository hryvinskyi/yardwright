//! `POST /ui/inbox/read`: marks as read what a tab of conversations showed, and shows the tab again.

use std::collections::BTreeSet;

use axum::Form;
use axum::extract::State;
use axum::extract::rejection::FormRejection;
use axum::http::StatusCode;
use axum::response::Response;
use serde::Deserialize;

use yw_app::use_cases::ReadTogether;
use yw_domain::ids::ThreadId;

use crate::error::ApiError;
use crate::fields::{message_in_body, parse, required, thread_in_body};
use crate::http::AppState;
use crate::ui::inbox::conversations;
use crate::ui::inbox::list::{TABS, Tab};
use crate::ui::inbox::marking::Unread;
use crate::ui::inbox::query::{ListQuery, RawQuery};
use crate::ui::inbox::summary::waiting_grants;
use crate::ui::notice::{Problem, notice, refused};
use crate::ui::render::see_other;
use crate::ui::screen::Screen;
use crate::ui::session::{PageSession, UiSession};
use crate::ui::shell::{self, Here};
use crate::ui::signed_page;

/// The fields of the form: the `tab` that was shown, the text `q` it was narrowed to, the
/// conversations to mark, `threads`, by their ids with a comma between them, and the last message to
/// mark, `through`.
#[derive(Default, Deserialize)]
pub struct ReadForm {
    csrf: Option<String>,
    tab: Option<String>,
    threads: Option<String>,
    through: Option<String>,
    q: Option<String>,
}

/// Marks as read the messages stored no later than `through` in those of the conversations `threads`
/// that the tab still shows. One that went to another tab since the page was read stays unread there,
/// and so does one that came to this tab since: the person did not see it. What is read already stays
/// read.
pub async fn read(
    State(state): State<AppState>,
    PageSession(session): PageSession,
    form: Result<Form<ReadForm>, FormRejection>,
) -> Response {
    let form = form.map(|Form(form)| form).unwrap_or_default();
    let query = ListQuery::of(RawQuery {
        tab: form.tab.clone(),
        q: form.q.clone(),
    });
    let back = query.address(None);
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
    match mark(&state, &session, &form, &query, &back).await {
        Ok(()) => signed_page(&session, see_other(&back)),
        Err(error) => refused(&state, &session, &error, Screen::Inbox, &back).await,
    }
}

async fn mark(
    state: &AppState,
    session: &UiSession,
    form: &ReadForm,
    query: &ListQuery,
    back: &str,
) -> Result<(), ApiError> {
    let tab = query
        .tab
        .filter(|tab| tab.marked_together)
        .ok_or_else(|| ApiError::invalid_field("tab", &rule()))?;
    let through = form.through.as_deref().unwrap_or_default();
    let through = message_in_body("through", parse("through", through, str::parse::<u64>)?)?;
    let shown = conversations_in(form)?;
    let here = Here::at(back.to_owned());
    let (_, loaded, links) = shell::load(state, session, Screen::Inbox, &here).await?;
    let (threads, summaries) = conversations(state, session, &links).await?;
    let waiting = waiting_grants(&loaded.unread);
    let talks = threads.iter().zip(&summaries);
    if let Some(unread) = Unread::of(tab, &query.q, talks, &waiting) {
        let which = ReadTogether::Upto {
            threads: unread.threads.intersection(&shown).copied().collect(),
            through,
        };
        let marking = &state.app.mark_read_together;
        marking.execute(session.actor(), which).await?;
    }
    Ok(())
}

/// The conversations a form names.
fn conversations_in(form: &ReadForm) -> Result<BTreeSet<ThreadId>, ApiError> {
    required("threads", form.threads.as_deref())?
        .split(',')
        .map(|id| thread_in_body("threads", Some(parse("threads", id, str::parse::<u64>)?)))
        .collect()
}

/// What the tab of a form is to be.
fn rule() -> String {
    let codes: Vec<&str> = (TABS.iter())
        .filter(|tab| tab.marked_together)
        .map(|tab: &Tab| tab.code)
        .collect();
    format!("it is one of {}", codes.join(", "))
}
