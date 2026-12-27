//! The notes of a work item: a member adds one, its author changes or deletes it, and anybody reacts
//! to it.

use axum::Json;
use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use yw_app::use_cases::{AddNoteInput, ChangeNoteInput, ReactToNoteInput, RunNote, RunNoteKind};
use yw_app::{Actor, AppError};
use yw_domain::ids::{ItemId, NoteId};
use yw_domain::item::{Note, NoteFiles, NoteText, Reaction};

use crate::auth::Authed;
use crate::error::ApiError;
use crate::fields::{files_in_body, item_in_path, note_in_path, parse, parse_required};
use crate::http::AppState;
use crate::routes::item_work::{path_item, sending_key, source_key};
use crate::views::reply;

/// The body of `POST /v1/items/{id}/notes`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NoteBody {
    text: Option<String>,
    publish: Option<bool>,
    source_key: Option<String>,
    run_note: Option<RunNoteBody>,
    files: Option<Vec<u64>>,
    key: Option<String>,
}

impl NoteBody {
    /// Whether a program records the note, and no member writes it by hand.
    fn is_scripted(&self) -> bool {
        self.source_key.is_some() || self.run_note.is_some()
    }

    /// The files sent ahead that go with the note. One that a program records takes none: found
    /// again by its key, it would be answered without a word about the files sent with it.
    fn files(&self) -> Result<NoteFiles, ApiError> {
        let named = self.files.as_deref().unwrap_or_default();
        if !named.is_empty() && self.is_scripted() {
            return Err(ApiError::invalid_field(
                "files",
                &"a note that a program records takes no files",
            ));
        }
        let files = files_in_body("files", named)?;
        Ok(NoteFiles::of(files).map_err(AppError::from)?)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RunNoteBody {
    run: String,
    turn: u32,
    kind: String,
}

#[derive(Serialize)]
struct NoteAnswer {
    note: MadeNoteView,
    existing: bool,
}

#[derive(Serialize)]
struct MadeNoteView {
    id: NoteId,
    #[serde(serialize_with = "time::serde::rfc3339::serialize")]
    at: OffsetDateTime,
    text: String,
    published: bool,
    #[serde(
        serialize_with = "time::serde::rfc3339::option::serialize",
        skip_serializing_if = "Option::is_none"
    )]
    edited_at: Option<OffsetDateTime>,
}

impl MadeNoteView {
    fn of(note: &Note) -> Self {
        Self {
            id: note.id,
            at: note.at,
            text: note.text.as_str().to_owned(),
            published: note.publish,
            edited_at: note.edited_at,
        }
    }
}

/// Adds a note to the item: `201` with it, `200` when its `key`, or the `source_key` of a scripted
/// note, names one already made, which is answered as it says now. With `publish: true` the
/// note is also meant for the item's issue in the tracker.
///
/// # Errors
/// `forbidden` for an integration, or for a `source_key` from a member who is not an admin;
/// `invalid_request` naming a missing or invalid field; `file_gone` and `too_many_files` for the
/// files; `not_found`.
pub async fn add(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
    body: Result<Json<NoteBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    let item = path_item(path)?;
    let Json(body) = body?;
    let key = sending_key(body.key.as_deref(), body.is_scripted())?;
    let input = AddNoteInput {
        item,
        text: parse_required("text", body.text.as_deref(), NoteText::parse)?,
        publish: body.publish.unwrap_or(false),
        source_key: source_key(body.source_key.as_deref())?,
        files: body.files()?,
    };
    let made = if let Some(id) = body.run_note {
        let kind = match id.kind.as_str() {
            "question" => RunNoteKind::Question,
            "answer" => RunNoteKind::Answer,
            _ => {
                return Err(ApiError::invalid_field(
                    "run_note.kind",
                    &"use question or answer",
                ));
            }
        };
        let turn = RunNote::parse(&id.run, id.turn, kind)
            .map_err(|error| ApiError::invalid_field("run_note", &error))?;
        let requested = input.text.clone();
        let made = state
            .app
            .add_note
            .execute_run_turn(&actor, input, &turn)
            .await?;
        if !turn.matches_text(requested.as_str(), made.note.text.as_str()) {
            return Err(ApiError::new(
                StatusCode::CONFLICT,
                "run_note_changed",
                "This run turn already has a different note. Retry with the original text.",
            ));
        }
        made
    } else if let Some(key) = key {
        let add = &state.app.add_note;
        add.execute_sent(&actor, input, &key).await?
    } else {
        state.app.add_note.execute(&actor, input).await?
    };
    let status = if made.existing {
        StatusCode::OK
    } else {
        StatusCode::CREATED
    };
    Ok(reply(
        status,
        &NoteAnswer {
            note: MadeNoteView::of(&made.note),
            existing: made.existing,
        },
    ))
}

/// The body of `PATCH /v1/items/{id}/notes/{note}`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChangeBody {
    text: Option<String>,
    only_from: Option<String>,
}

#[derive(Serialize)]
struct ChangedAnswer {
    note: MadeNoteView,
    /// Whether the note said something else before.
    changed: bool,
}

/// Changes what a note says, for its author. With `only_from`, the text the change was made from, a
/// note that says something else by now stays as it is.
///
/// # Errors
/// `forbidden` for an integration and for whoever did not write the note; `invalid_request` naming a
/// missing or invalid field; `note_stays` (`409`) for a note that is also a comment in the tracker or
/// that a program recorded; `note_edited_meanwhile` (`409`); `not_found`.
pub async fn change(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<(String, String)>, PathRejection>,
    body: Result<Json<ChangeBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    let (item, note) = note_of(path)?;
    let Json(body) = body?;
    let input = ChangeNoteInput {
        item,
        note,
        text: parse_required("text", body.text.as_deref(), NoteText::parse)?,
        only_from: (body.only_from.as_deref())
            .map(|text| parse("only_from", text, NoteText::parse))
            .transpose()?,
    };
    let changed = state.app.change_note.execute(&actor, input).await?;
    Ok(reply(
        StatusCode::OK,
        &ChangedAnswer {
            note: MadeNoteView::of(&changed.note),
            changed: changed.changed,
        },
    ))
}

#[derive(Serialize)]
struct RemovedAnswer {
    /// Whether there was such a note to delete.
    removed: bool,
}

/// Deletes a note and the reactions to it, for its author: `200` with `removed: false` when it is
/// not there any more.
///
/// # Errors
/// As [`change`], but for the body's.
pub async fn remove(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<(String, String)>, PathRejection>,
) -> Result<Response, ApiError> {
    let (item, note) = note_of(path)?;
    let removed = state.app.remove_note.execute(&actor, item, note).await?;
    Ok(reply(StatusCode::OK, &RemovedAnswer { removed }))
}

#[derive(Serialize)]
struct ReactedAnswer {
    /// Whether the member's reaction is there now.
    given: bool,
    /// Whether that is news: it was not so before.
    changed: bool,
}

/// Gives a note the caller's reaction, whoever wrote it.
///
/// # Errors
/// `forbidden` for an integration; `invalid_request` naming `reaction` for one there is not;
/// `not_found`.
pub async fn react(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<(String, String, String)>, PathRejection>,
) -> Result<Response, ApiError> {
    reacted(&state, &actor, path, true).await
}

/// Takes the caller's reaction to a note back.
///
/// # Errors
/// As [`react`].
pub async fn take_reaction_back(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<(String, String, String)>, PathRejection>,
) -> Result<Response, ApiError> {
    reacted(&state, &actor, path, false).await
}

async fn reacted(
    state: &AppState,
    actor: &Actor,
    path: Result<Path<(String, String, String)>, PathRejection>,
    given: bool,
) -> Result<Response, ApiError> {
    let Path((item, note, reaction)) = path?;
    let input = ReactToNoteInput {
        item: item_in_path(&item)?,
        note: note_in_path(&note)?,
        reaction: parse("reaction", &reaction, Reaction::parse)?,
        given,
    };
    let changed = state.app.react_to_note.execute(actor, input).await?;
    Ok(reply(StatusCode::OK, &ReactedAnswer { given, changed }))
}

/// The item and its note that a path names.
fn note_of(
    path: Result<Path<(String, String)>, PathRejection>,
) -> Result<(ItemId, NoteId), ApiError> {
    let Path((item, note)) = path?;
    Ok((item_in_path(&item)?, note_in_path(&note)?))
}
