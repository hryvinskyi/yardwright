//! Questions waiting on the signed-in member and replies awaiting pickup by their runs.

use std::collections::BTreeMap;

use askama::Template;
use axum::Form;
use axum::extract::rejection::{FormRejection, PathRejection};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::Deserialize;

use yw_app::use_cases::{QuestionChannel, RunAnswer, RunQuestion, RunQuestionHold};
use yw_domain::notify::ChannelKind;

use crate::error::ApiError;
use crate::fields::item_in_path;
use crate::http::AppState;
use crate::ui::links::{TicketView, shown};
use crate::ui::notice::{Problem, notice, refused};
use crate::ui::render::{html, see_other};
use crate::ui::screen::Screen;
use crate::ui::session::PageSession;
use crate::ui::shell::{self, Here, ShellView};
use crate::ui::signed_page;

#[derive(Template)]
#[template(path = "screens/questions.html")]
struct QuestionsPage {
    shell: ShellView,
    questions: Vec<AskedOf>,
    channels: Vec<QuestionChannel>,
    /// Whether the settings have a place to confirm a mail address.
    offers_mail: bool,
}

/// A question, and the item it is about as the other pages name it.
struct AskedOf {
    question: RunQuestion,
    ticket: TicketView,
    /// The title of the item; `None` for one that neither a claim nor the queue shows.
    title: Option<String>,
}

/// Reads the questions and the badge from a single snapshot.
///
/// # Errors
/// A refusal of the caller or a failure to load the page.
pub async fn page(
    State(state): State<AppState>,
    PageSession(session): PageSession,
    here: Here,
) -> Result<Response, ApiError> {
    session.actor().require_person()?;
    let (shell, loaded, links) = shell::load(&state, &session, Screen::Questions, &here).await?;
    let title_of = |id| {
        let mut items = shown(&loaded.status).map(|(item, _)| item);
        items
            .find(|item| item.id == id)
            .map(|item| item.title.to_string())
    };
    let questions = loaded.questions.into_iter().map(|question| AskedOf {
        ticket: TicketView::of_item(question.item, &links),
        title: title_of(question.item),
        question,
    });
    let page = QuestionsPage {
        shell,
        questions: questions.collect(),
        channels: state.app.run_questions.preferences(session.actor()).await?,
        offers_mail: state.app.sign_in_by_mail.is_offered(),
    };
    Ok(signed_page(&session, html(StatusCode::OK, &page)))
}

/// The fields submitted by the answer form.
#[derive(Deserialize)]
pub struct AnswerForm {
    csrf: Option<String>,
    answer: Option<String>,
    /// `choice-<number of the question>`: the number of the answer taken, empty for the member's own
    /// words.
    #[serde(flatten)]
    choices: BTreeMap<String, String>,
}

impl AnswerForm {
    fn said(self) -> Result<RunAnswer, ApiError> {
        let number = |text: &str| {
            text.parse::<usize>()
                .map_err(|error| ApiError::invalid_field("choice", &error))
        };
        let taken = self.choices.iter().filter_map(|(name, choice)| {
            let question = name.strip_prefix("choice-")?;
            (!choice.is_empty()).then_some((question, choice))
        });
        Ok(RunAnswer {
            taken: taken
                .map(|(question, choice)| Ok((number(question)?, number(choice)?)))
                .collect::<Result<_, ApiError>>()?,
            words: self.answer.unwrap_or_default().trim().to_owned(),
        })
    }
}

/// Queues a reply for exactly the turn shown when the member began typing.
pub async fn answer(
    State(state): State<AppState>,
    PageSession(session): PageSession,
    path: Result<Path<(String, String, u32)>, PathRejection>,
    form: Result<Form<AnswerForm>, FormRejection>,
) -> Response {
    let screen = Screen::Questions;
    let back = screen.path();
    let form = form.ok().map(|Form(form)| form);
    if !session.accepts(form.as_ref().and_then(|form| form.csrf.as_deref())) {
        return notice(
            &state,
            &session,
            StatusCode::FORBIDDEN,
            Problem::FormExpired,
            screen,
            back,
        )
        .await;
    }
    let result: Result<(), ApiError> = async {
        let Path((id, run, turn)) = path?;
        let item = item_in_path(&id)?;
        let question = RunQuestionHold::parse(&run, turn)
            .map_err(|error| ApiError::invalid_field("run_question", &error))?;
        let answer = form.map(AnswerForm::said).transpose()?.unwrap_or_default();
        state
            .app
            .run_questions
            .answer(session.actor(), item, &question, answer)
            .await?;
        Ok(())
    }
    .await;
    match result {
        Ok(()) => signed_page(&session, see_other(back)),
        Err(error) => refused(&state, &session, &error, screen, back).await,
    }
}

/// A single channel can change without rewriting any other preference.
#[derive(Deserialize)]
pub struct AlertForm {
    csrf: Option<String>,
    enabled: Option<bool>,
}

/// Changes one alert preference for the signed-in member.
pub async fn preference(
    State(state): State<AppState>,
    PageSession(session): PageSession,
    path: Result<Path<String>, PathRejection>,
    form: Result<Form<AlertForm>, FormRejection>,
) -> Response {
    let screen = Screen::Questions;
    let back = screen.path();
    let form = form.ok().map(|Form(form)| form);
    if !session.accepts(form.as_ref().and_then(|form| form.csrf.as_deref())) {
        return notice(
            &state,
            &session,
            StatusCode::FORBIDDEN,
            Problem::FormExpired,
            screen,
            back,
        )
        .await;
    }
    let result: Result<(), ApiError> = async {
        let Path(kind) = path?;
        let kind =
            ChannelKind::parse(&kind).map_err(|error| ApiError::invalid_field("kind", &error))?;
        let enabled = form.and_then(|form| form.enabled).unwrap_or_default();
        state
            .app
            .run_questions
            .set_preference(session.actor(), kind, enabled)
            .await?;
        Ok(())
    }
    .await;
    match result {
        Ok(()) => signed_page(&session, see_other(back)),
        Err(error) => refused(&state, &session, &error, screen, back).await,
    }
}
