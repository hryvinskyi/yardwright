//! What changes the documents of a project. Each answers with what became of the document, and a request that is
//! sent again does nothing more.

use std::collections::BTreeSet;

use axum::Json;
use axum::body::Body;
use axum::extract::rejection::{JsonRejection, PathRejection, QueryRejection};
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use serde::{Deserialize, Serialize};

use yw_app::use_cases::{
    ChangeOutcome, EditDocumentInput, EraseDocumentTextsInput, MadeFrom, MoveDocumentInput,
    RejoinDocumentInput, RemoveDocumentInput, RestoreDocumentInput, SettleConflictInput,
    WriteDocumentInput,
};
use yw_app::{Actor, AppError, DocumentRefused};
use yw_domain::document::{ConflictEnd, DocumentKind, DocumentPath};
use yw_domain::ids::{ConflictId, VersionId};
use yw_domain::item::SendingKey;
use yw_domain::run::RunKey;
use yw_notes::{Edit, Fingerprint, ParagraphAt};

use super::{document_at, version_in};
use crate::auth::Authed;
use crate::error::ApiError;
use crate::fields::{conflict_in_path, made_run, parse, parse_required, record_in_field, required};
use crate::http::AppState;
use crate::incoming::Incoming;
use crate::views::documents::{ChangeView, PlaceView};
use crate::views::reply;

/// The most versions that one request erases.
const MOST_ERASED: usize = 200;

fn run_in(run: Option<&str>) -> Result<Option<RunKey>, ApiError> {
    run.map(|run| parse("run", run, made_run)).transpose()
}

fn required_version(field: &str, number: Option<u64>) -> Result<VersionId, ApiError> {
    record_in_field(field, required(field, number)?, VersionId)
}

/// The query of `PUT /v1/knowledge/document`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WriteQuery {
    path: Option<String>,
    id: Option<u64>,
    key: Option<String>,
    from: Option<u64>,
    #[serde(default)]
    accept_loss: bool,
    run: Option<String>,
}

/// Writes a whole document, whose content is the body: a new one without `from`, `201`, or the one whose version
/// `from` it was made of. What others changed since that version stays; where they changed the same paragraph,
/// theirs stays in the document and the one sent becomes a conflict.
///
/// # Errors
/// `forbidden`, `knowledge_off`, `not_found`; `invalid_request` naming `path`, `id`, `key`, `from`, `run` or
/// `body`; `document_exists`, `document_removed`, `path_being_rewritten`, `path_linked`, `version_elsewhere`,
/// `text_erased`, `key_taken`, `document_too_large`, `not_text`, `text_lost` without `accept_loss`,
/// `documents_full`, `files_full`, `document_busy`; `too_many_uploads` when no turn came; and the refusals of a
/// caller, whose body goes by as every other refused one does.
pub async fn write(
    State(state): State<AppState>,
    caller: Result<Authed, ApiError>,
    query: Result<Query<WriteQuery>, QueryRejection>,
    headers: HeaderMap,
    body: Body,
) -> Result<Response, ApiError> {
    let mut content = Incoming::of(&headers, body);
    let answer = match caller {
        Ok(Authed(actor)) => take_in(&state, &actor, query, &mut content).await,
        Err(refused) => Err(refused),
    };
    content.discard().await;
    answer
}

async fn take_in(
    state: &AppState,
    actor: &Actor,
    query: Result<Query<WriteQuery>, QueryRejection>,
    content: &mut Incoming,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let Query(query) = query?;
    let input = WriteDocumentInput {
        document: document_at(query.path.as_deref(), query.id)?,
        from: version_in("from", query.from)?,
        key: parse_required("key", query.key.as_deref(), SendingKey::parse)?,
        accepts_loss: query.accept_loss,
        run: run_in(query.run.as_deref())?,
    };
    let write = &state.app.write_document;
    let most = write.announce(actor, &input, content.declared()).await?;
    let _place = (state.files.uploads.take(actor).await).ok_or_else(ApiError::too_many_uploads)?;
    let content = content.read_or(most, too_large).await?;
    let is_new = input.from.is_none();
    let change = write.execute(actor, input, content).await?;
    let status = match change.outcome {
        ChangeOutcome::Written if is_new => StatusCode::CREATED,
        ChangeOutcome::Written | ChangeOutcome::Unchanged | ChangeOutcome::Existing => {
            StatusCode::OK
        }
    };
    Ok(reply(status, &ChangeView::of(change)))
}

/// The refusal of a document longer than `most`, the limit of its kind.
fn too_large(most: u64) -> ApiError {
    let kind = if most == DocumentKind::Note.most_bytes() {
        DocumentKind::Note
    } else {
        DocumentKind::File
    };
    AppError::from(DocumentRefused::TooLarge { kind }).into()
}

/// The body of `POST /v1/knowledge/document/rejoin`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RejoinBody {
    path: Option<String>,
    id: Option<u64>,
    key: Option<String>,
    text: Option<String>,
    base: Option<String>,
    from: Option<u64>,
    #[serde(default)]
    accept_loss: bool,
    run: Option<String>,
}

/// Takes in the whole text of a note from a program that was away too long to go on with the joint one. It was
/// made from the text `base`, which the document said once, or from the version `from`; with neither of them, all
/// of it becomes a conflict. So does a text for a note that was removed, and one that the note has no room for.
///
/// # Errors
/// `forbidden`, `knowledge_off`, `not_found`; `invalid_request` naming `path`, `id`, `key`, `text`, `base`, `from`
/// or `run`; `not_a_note`, `version_elsewhere`, `key_taken`, `text_lost` without `accept_loss`, `document_busy`.
pub async fn rejoin(
    State(state): State<AppState>,
    Authed(actor): Authed,
    body: Result<Json<RejoinBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let Json(body) = body?;
    let from = match (body.base, version_in("from", body.from)?) {
        (Some(base), None) => MadeFrom::Text(base),
        (None, Some(version)) => MadeFrom::Version(version),
        (None, None) => MadeFrom::Unknown,
        (Some(_), Some(_)) => {
            let rule = "name the text that it was made from, or the version, and not both";
            return Err(ApiError::invalid_field("base", &rule));
        }
    };
    let input = RejoinDocumentInput {
        document: document_at(body.path.as_deref(), body.id)?,
        from,
        key: parse_required("key", body.key.as_deref(), SendingKey::parse)?,
        accepts_loss: body.accept_loss,
        run: run_in(body.run.as_deref())?,
    };
    let text = required("text", body.text)?;
    let rejoin = &state.app.rejoin_document;
    let change = rejoin.execute(&actor, input, text).await?;
    Ok(reply(StatusCode::OK, &ChangeView::of(change)))
}

/// The body of `POST /v1/knowledge/document/edit`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EditBody {
    path: Option<String>,
    id: Option<u64>,
    key: Option<String>,
    edits: Option<Vec<EditStep>>,
    run: Option<String>,
}

/// One change of a note.
#[derive(Deserialize)]
#[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
enum EditStep {
    /// Puts a text in place of a paragraph.
    Replace {
        fingerprint: String,
        headings: Option<Vec<String>>,
        nth: Option<usize>,
        text: String,
    },
    /// Takes a paragraph out.
    Remove {
        fingerprint: String,
        headings: Option<Vec<String>>,
        nth: Option<usize>,
    },
    /// Puts a text below a paragraph.
    After {
        fingerprint: String,
        headings: Option<Vec<String>>,
        nth: Option<usize>,
        text: String,
    },
    /// Puts a text at the end of what stands right under a heading.
    Under { headings: Vec<String>, text: String },
}

impl EditStep {
    fn edit(self) -> Result<Edit, ApiError> {
        let paragraph = |fingerprint: String, headings, nth| {
            let fingerprint = Fingerprint::parse(&fingerprint).ok_or_else(|| {
                let rule = "a fingerprint is 64 lowercase hexadecimal digits";
                ApiError::invalid_field("fingerprint", &rule)
            })?;
            Ok::<_, ApiError>(ParagraphAt {
                fingerprint,
                headings,
                nth,
            })
        };
        Ok(match self {
            Self::Replace {
                fingerprint,
                headings,
                nth,
                text,
            } => Edit::Replace {
                paragraph: paragraph(fingerprint, headings, nth)?,
                text,
            },
            Self::Remove {
                fingerprint,
                headings,
                nth,
            } => Edit::Remove {
                paragraph: paragraph(fingerprint, headings, nth)?,
            },
            Self::After {
                fingerprint,
                headings,
                nth,
                text,
            } => Edit::After {
                paragraph: paragraph(fingerprint, headings, nth)?,
                text,
            },
            Self::Under { headings, text } => Edit::Under { headings, text },
        })
    }
}

/// Changes paragraphs of a note as it is now, all of them or none.
///
/// # Errors
/// `forbidden`, `knowledge_off`, `not_found`; `invalid_request` naming `path`, `id`, `key`, `edits`, `fingerprint`
/// or `run`; `document_removed`, `not_a_note`, `key_taken`, `document_too_large`, `document_busy`;
/// `paragraph_unknown` and `paragraph_ambiguous` with the paragraphs that are there; `heading_unknown`,
/// `heading_ambiguous`, `edit_empty`, `edit_twice`, `edit_spills`.
pub async fn edit(
    State(state): State<AppState>,
    Authed(actor): Authed,
    body: Result<Json<EditBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let Json(body) = body?;
    let steps = required("edits", body.edits)?;
    if steps.is_empty() {
        let rule = "name at least one change";
        return Err(ApiError::invalid_field("edits", &rule));
    }
    let edits = steps.into_iter().map(EditStep::edit);
    let input = EditDocumentInput {
        document: document_at(body.path.as_deref(), body.id)?,
        edits: edits.collect::<Result<_, _>>()?,
        key: parse_required("key", body.key.as_deref(), SendingKey::parse)?,
        run: run_in(body.run.as_deref())?,
    };
    let change = state.app.edit_document.execute(&actor, input).await?;
    Ok(reply(StatusCode::OK, &ChangeView::of(change)))
}

/// The body of `POST /v1/knowledge/document/move`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MoveBody {
    path: Option<String>,
    id: Option<u64>,
    to: Option<String>,
    from: Option<u64>,
    run: Option<String>,
}

/// Moves a document to the path `to`, unless somebody moved it after the version `from`. The links to it in other
/// notes are rewritten soon after.
///
/// # Errors
/// `forbidden`, `knowledge_off`, `not_found`; `invalid_request` naming `path`, `id`, `to`, `from` or `run`;
/// `version_outdated`, `document_removed`, `document_exists`, `kind_changed`, `path_being_rewritten`,
/// `path_linked`, `version_elsewhere`, `document_busy`.
pub async fn relocate(
    State(state): State<AppState>,
    Authed(actor): Authed,
    body: Result<Json<MoveBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let Json(body) = body?;
    let input = MoveDocumentInput {
        document: document_at(body.path.as_deref(), body.id)?,
        to: parse_required("to", body.to.as_deref(), DocumentPath::parse)?,
        from: required_version("from", body.from)?,
        run: run_in(body.run.as_deref())?,
    };
    let change = state.app.move_document.execute(&actor, input).await?;
    Ok(reply(StatusCode::OK, &ChangeView::of(change)))
}

/// The body of `POST /v1/knowledge/document/remove`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RemoveBody {
    path: Option<String>,
    id: Option<u64>,
    from: Option<u64>,
    run: Option<String>,
}

/// Removes a document whose latest version is `from`. Its history stays.
///
/// # Errors
/// `forbidden`, `knowledge_off`, `not_found`; `invalid_request` naming `path`, `id`, `from` or `run`;
/// `version_outdated`, `version_elsewhere`.
pub async fn remove(
    State(state): State<AppState>,
    Authed(actor): Authed,
    body: Result<Json<RemoveBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let Json(body) = body?;
    let input = RemoveDocumentInput {
        document: document_at(body.path.as_deref(), body.id)?,
        from: required_version("from", body.from)?,
        run: run_in(body.run.as_deref())?,
    };
    let change = state.app.remove_document.execute(&actor, input).await?;
    Ok(reply(StatusCode::OK, &ChangeView::of(change)))
}

/// The body of `POST /v1/knowledge/document/restore`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RestoreBody {
    path: Option<String>,
    id: Option<u64>,
    from: Option<u64>,
    version: Option<u64>,
    to: Option<String>,
    run: Option<String>,
}

#[derive(Serialize)]
struct RestoreAnswer {
    #[serde(flatten)]
    change: ChangeView,
    /// The documents to which links in the text that came back lead now, and did not when it was written.
    led_elsewhere: Vec<PlaceView>,
}

/// Brings back a removed document whose latest version is `from`, at its last path or at `to`; with `version`, a
/// document gets back what it held then, one that is there too.
///
/// # Errors
/// `forbidden`, `knowledge_off`, `not_found`; `invalid_request` naming `path`, `id`, `from`, `version`, `to` or
/// `run`; `version_outdated`, `version_elsewhere`, `document_not_removed`, `document_exists`, `kind_changed`,
/// `text_erased`, `documents_full`, `path_being_rewritten`, `path_linked`, `document_busy`.
pub async fn restore(
    State(state): State<AppState>,
    Authed(actor): Authed,
    body: Result<Json<RestoreBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let Json(body) = body?;
    let to = body.to.as_deref();
    let input = RestoreDocumentInput {
        document: document_at(body.path.as_deref(), body.id)?,
        from: required_version("from", body.from)?,
        version: version_in("version", body.version)?,
        to: to
            .map(|to| parse("to", to, DocumentPath::parse))
            .transpose()?,
        run: run_in(body.run.as_deref())?,
    };
    let restored = state.app.restore_document.execute(&actor, input).await?;
    let answer = RestoreAnswer {
        change: ChangeView::of(restored.change),
        led_elsewhere: PlaceView::of_all(restored.led_elsewhere),
    };
    Ok(reply(StatusCode::OK, &answer))
}

/// The body of `POST /v1/knowledge/document/erase`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EraseBody {
    path: Option<String>,
    id: Option<u64>,
    versions: Option<Vec<u64>>,
}

#[derive(Serialize)]
struct EraseAnswer {
    /// The versions that held something and hold nothing any more.
    erased: BTreeSet<VersionId>,
    /// How many other versions in the project hold the same as one of those erased now did.
    held_elsewhere: u64,
    /// The open conflicts that were made from one of them or against it, and those of any document whose file one
    /// of them held until now: of an erasure sent again only the first.
    conflicts: BTreeSet<ConflictId>,
}

/// Erases, for an admin, what earlier versions of a document held. Their places in the history stay, and snapshots
/// of the database keep the content until their time is over. With an empty list, only what the document's editors
/// share is begun anew, which frees a note that cannot be written because that is damaged.
///
/// # Errors
/// `forbidden` for anybody but an admin; `knowledge_off`, `not_found`; `invalid_request` naming `path`, `id` or
/// `versions`; `version_latest`, `version_elsewhere`.
pub async fn erase(
    State(state): State<AppState>,
    Authed(actor): Authed,
    body: Result<Json<EraseBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    actor.require_admin()?;
    let Json(body) = body?;
    let versions = required("versions", body.versions)?;
    if versions.len() > MOST_ERASED {
        let rule = format!("name at most {MOST_ERASED} versions");
        return Err(ApiError::invalid_field("versions", &rule));
    }
    let versions = versions
        .into_iter()
        .map(|number| record_in_field("versions", number, VersionId));
    let input = EraseDocumentTextsInput {
        document: document_at(body.path.as_deref(), body.id)?,
        versions: versions.collect::<Result<_, _>>()?,
    };
    let erased = state.app.erase_document_texts.execute(&actor, input);
    let erased = erased.await?;
    let answer = EraseAnswer {
        erased: erased.erased,
        held_elsewhere: erased.held_elsewhere,
        conflicts: erased.conflicts,
    };
    Ok(reply(StatusCode::OK, &answer))
}

/// The body of `POST /v1/knowledge/conflicts/{id}/settle`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SettleBody {
    end: Option<ConflictEnd>,
    run: Option<String>,
}

/// Settles a conflict: `taken` puts the other edition into the document, in the place of the one that stands
/// there, and `dropped` leaves the document as it is.
///
/// # Errors
/// `forbidden`, `knowledge_off`, `not_found`; `invalid_request` naming `end` or `run`; `conflict_settled` when it
/// ended in the other way; `place_changed`, `text_erased`, `document_removed`, `document_too_large`,
/// `document_busy`.
pub async fn settle(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
    body: Result<Json<SettleBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let Path(id) = path?;
    let Json(body) = body?;
    let input = SettleConflictInput {
        conflict: conflict_in_path(&id)?,
        end: required("end", body.end)?,
        run: run_in(body.run.as_deref())?,
    };
    let settle = &state.app.settle_document_conflict;
    let change = settle.execute(&actor, input).await?;
    Ok(reply(StatusCode::OK, &ChangeView::of(change)))
}
