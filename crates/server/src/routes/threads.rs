//! `POST /v1/threads`, `GET /v1/threads`, `GET /v1/threads/{id}`, `POST /v1/threads/{id}/messages`,
//! `POST /v1/threads/{id}/read`, `POST /v1/threads/read` and `GET /v1/inbox`: conversations between
//! the people of a project. A thread the caller may not read is answered as missing, the same as one that does not
//! exist. Integrations take no part: every route refuses them before reading the request.
//!
//! A message is written with an `importance` (`normal` when left out) and may ask each recipient to
//! acknowledge it (`ack_required`, false when left out).

use axum::Json;
use axum::extract::rejection::{JsonRejection, PathRejection, QueryRejection};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::{Deserialize, Serialize};

use yw_app::Actor;
use yw_app::use_cases::{Addressees, InboxQuery, PostMessageInput, ReadTogether, StartThreadInput};
use yw_domain::handle::Handle;
use yw_domain::ids::{ItemId, ThreadId};
use yw_domain::message::{Body, Importance, SessionLabel, Subject};

use crate::auth::Authed;
use crate::error::ApiError;
use crate::fields::{item_in_body, parse, parse_required, record_id_text, switch, thread_in_path};
use crate::http::AppState;
use crate::routes::item_work::sending_key;
use crate::views::slots::PendingOfferView;
use crate::views::{
    DeliverableView, GrantAskView, MessageView, NoSessionAtWorkView, ThreadSummaryView, ThreadView,
    UnackedView, UnreadConversationsView, reply,
};

/// The body of `POST /v1/threads`.
#[derive(Deserialize)]
pub struct StartBody {
    subject: Option<String>,
    to: Option<Vec<String>>,
    to_project: Option<bool>,
    item: Option<u64>,
    label: Option<String>,
    body: Option<String>,
    importance: Option<String>,
    ack_required: Option<bool>,
    key: Option<String>,
}

#[derive(Serialize)]
struct StartedAnswer {
    thread: ThreadView,
    message: MessageView,
    no_session_at_work: Vec<NoSessionAtWorkView>,
    existing: bool,
}

/// Starts a thread with its first message, addressed either to the members `to` names by handle
/// or, with `to_project: true`, to every person in the project; `item` is the work item it is
/// about, `label` the session label it is signed with, `importance` and `ack_required` what the
/// first message asks of its recipients. Answers `201` with both and `no_session_at_work`: the
/// members it names none of whose sessions was seen within the last hour, each with whether they
/// hold a live claim. The message is sent all the same. A `key` the caller gave an earlier
/// conversation answers that one with `200`, and nothing is sent.
///
/// # Errors
/// `forbidden` for an integration; `not_found` for an unknown recipient or item;
/// `not_a_recipient` for an integration named in `to`; `no_recipients` for an empty `to`;
/// `invalid_request` for a missing or invalid field, or for both `to` and `to_project`.
pub async fn start(
    State(state): State<AppState>,
    Authed(actor): Authed,
    body: Result<Json<StartBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let Json(body) = body?;
    let input = StartThreadInput {
        subject: parse_required("subject", body.subject.as_deref(), Subject::parse)?,
        to: addressees(body.to, body.to_project)?,
        item: body
            .item
            .map(|number| item_in_body("item", Some(number)))
            .transpose()?,
        label: parse_required("label", body.label.as_deref(), SessionLabel::parse)?,
        body: parse_required("body", body.body.as_deref(), Body::parse)?,
        importance: importance(body.importance.as_deref())?,
        ack_required: body.ack_required.unwrap_or(false),
    };
    start_with(&state, &actor, input, body.key.as_deref()).await
}

/// Starts the thread `input` describes, under the key `key` spells when it is given, and answers as
/// `POST /v1/threads` does.
///
/// # Errors
/// `invalid_request` for a text that is no key; the answer for the use case's failure.
pub async fn start_with(
    state: &AppState,
    actor: &Actor,
    input: StartThreadInput,
    key: Option<&str>,
) -> Result<Response, ApiError> {
    let start = &state.app.start_thread;
    let started = match sending_key(key, false)? {
        Some(key) => start.execute_sent(actor, input, &key).await?,
        None => start.execute(actor, input).await?,
    };
    let status = if started.existing {
        StatusCode::OK
    } else {
        StatusCode::CREATED
    };
    let answer = StartedAnswer {
        thread: ThreadView::of(started.thread),
        message: MessageView::of(started.message),
        no_session_at_work: NoSessionAtWorkView::all(started.no_session_at_work),
        existing: started.existing,
    };
    Ok(reply(status, &answer))
}

/// The importance a body names; `normal` when it names none.
fn importance(text: Option<&str>) -> Result<Importance, ApiError> {
    text.map_or(Ok(Importance::Normal), |text| {
        parse("importance", text, Importance::parse)
    })
}

/// Whom a new thread goes to: the handles of `to`, or the project when `to_project` is true.
fn addressees(to: Option<Vec<String>>, to_project: Option<bool>) -> Result<Addressees, ApiError> {
    match (to, to_project.unwrap_or(false)) {
        (Some(_), true) => Err(ApiError::invalid_field(
            "to",
            &"name members in 'to' or set 'to_project', not both",
        )),
        (None, true) => Ok(Addressees::Project),
        (Some(handles), false) => handles
            .iter()
            .map(|text| parse("to", text, Handle::parse))
            .collect::<Result<_, _>>()
            .map(Addressees::Members),
        (None, false) => Err(ApiError::missing_field("to")),
    }
}

/// The body of `POST /v1/threads/{id}/messages`.
#[derive(Deserialize)]
pub struct PostBody {
    label: Option<String>,
    body: Option<String>,
    importance: Option<String>,
    ack_required: Option<bool>,
    key: Option<String>,
}

#[derive(Serialize)]
struct PostedAnswer {
    message: MessageView,
    no_session_at_work: Vec<NoSessionAtWorkView>,
    existing: bool,
}

/// Posts a message to a thread the caller may read, signed with the session label `label`, asking
/// what `importance` and `ack_required` say of its recipients. Answers `201` with the message and
/// `no_session_at_work`: the members it reaches in a thread addressed to members (its author and
/// the members it names, but the caller) none of whose sessions was seen within the last hour,
/// each with whether they hold a live claim. The message is posted all the same. A `key` the caller
/// gave an earlier message of the thread answers that one with `200`, and nothing is posted.
///
/// # Errors
/// `forbidden` for an integration; `not_found` for a thread the caller may not read;
/// `invalid_request` for a missing or invalid field.
pub async fn post(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
    body: Result<Json<PostBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let thread = path_thread(path)?;
    let Json(body) = body?;
    let input = PostMessageInput {
        thread,
        label: parse_required("label", body.label.as_deref(), SessionLabel::parse)?,
        body: parse_required("body", body.body.as_deref(), Body::parse)?,
        importance: importance(body.importance.as_deref())?,
        ack_required: body.ack_required.unwrap_or(false),
    };
    let post = &state.app.post_message;
    let posted = match sending_key(body.key.as_deref(), false)? {
        Some(key) => post.execute_sent(&actor, input, &key).await?,
        None => post.execute(&actor, input).await?,
    };
    let status = if posted.existing {
        StatusCode::OK
    } else {
        StatusCode::CREATED
    };
    let answer = PostedAnswer {
        message: MessageView::of(posted.message),
        no_session_at_work: NoSessionAtWorkView::all(posted.no_session_at_work),
        existing: posted.existing,
    };
    Ok(reply(status, &answer))
}

/// The query of `GET /v1/threads`.
#[derive(Deserialize)]
pub struct ListQuery {
    item: Option<String>,
}

#[derive(Serialize)]
struct ThreadsAnswer {
    threads: Vec<ThreadSummaryView>,
}

/// Lists the threads the caller may read, newest activity first; only those about the work item
/// `item`, when given.
///
/// # Errors
/// `forbidden` for an integration; `invalid_request` for an `item` that is not an id;
/// `invalid_query` for a malformed query string.
pub async fn list(
    State(state): State<AppState>,
    Authed(actor): Authed,
    query: Result<Query<ListQuery>, QueryRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let Query(query) = query?;
    let item = query
        .item
        .as_deref()
        .map(|text| parse("item", text, record_id_text).map(ItemId))
        .transpose()?;
    let threads = state.app.list_threads.execute(&actor, item).await?;
    Ok(reply(StatusCode::OK, &threads_answer(threads)))
}

/// The query of `GET /v1/inbox`.
#[derive(Deserialize)]
pub struct InboxParams {
    unread: Option<String>,
    unacked: Option<String>,
    deliverable: Option<String>,
}

#[derive(Serialize)]
struct InboxAnswer {
    threads: Vec<ThreadSummaryView>,
    #[serde(skip_serializing_if = "Option::is_none")]
    unacked: Option<Vec<UnackedView>>,
    offers: Vec<PendingOfferView>,
    #[serde(skip_serializing_if = "Option::is_none")]
    deliverable: Option<Vec<DeliverableView>>,
    grant_asks: Vec<GrantAskView>,
    unread_conversations: UnreadConversationsView,
}

/// Lists the threads waiting for the caller, newest activity first, each with how many of its
/// messages they have not read and how many await their acknowledgement; with `unread=true`, only
/// the threads that have unread messages. With `unacked=1` the answer also lists, under
/// `unacked`, every message awaiting the caller's acknowledgement, newest first, with its thread.
/// With `deliverable=1` it lists, under `deliverable`, the messages still to be delivered to the
/// caller's agent while it works, newest first: written by someone else within the last day,
/// reaching the caller, either awaiting their acknowledgement or unread and either a member's
/// message in a conversation addressed to members (at any importance) or high or urgent, and not
/// yet delivered to any of the caller's sessions. `offers` lists every slot on offer to the caller, with when the offer
/// lapses. `grant_asks` lists the grants asked of the caller that wait for their decision, newest
/// first: asked in a conversation the caller wrote nothing in, while the asker's claim on the item
/// and the caller's claim on the area are live and no grant of the caller's answers it.
/// Each thread splits its unread messages into those a member wrote and those yw wrote, and
/// `unread_conversations` counts the conversations the caller may read with unread messages of
/// each, whatever `unread` leaves out of `threads`.
///
/// # Errors
/// `forbidden` for an integration; `invalid_request` for an `unread`, `unacked` or `deliverable`
/// that is not a switch; `invalid_query` for a malformed query string.
pub async fn inbox(
    State(state): State<AppState>,
    Authed(actor): Authed,
    query: Result<Query<InboxParams>, QueryRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let Query(query) = query?;
    let flag = |field: &str, text: Option<&str>| {
        text.map(|text| parse(field, text, switch))
            .transpose()
            .map(|value| value.unwrap_or(false))
    };
    let asked = InboxQuery {
        unread_only: flag("unread", query.unread.as_deref())?,
        unacked: flag("unacked", query.unacked.as_deref())?,
        deliverable: flag("deliverable", query.deliverable.as_deref())?,
    };
    let inbox = state.app.inbox.execute(&actor, asked).await?;
    let answer = InboxAnswer {
        threads: inbox
            .threads
            .into_iter()
            .map(ThreadSummaryView::of)
            .collect(),
        unacked: inbox
            .unacked
            .map(|messages| messages.into_iter().map(UnackedView::of).collect()),
        offers: inbox.offers.into_iter().map(PendingOfferView::of).collect(),
        deliverable: inbox
            .deliverable
            .map(|messages| messages.into_iter().map(DeliverableView::of).collect()),
        grant_asks: inbox.grant_asks.into_iter().map(GrantAskView::of).collect(),
        unread_conversations: UnreadConversationsView::of(inbox.unread_conversations),
    };
    Ok(reply(StatusCode::OK, &answer))
}

fn threads_answer(threads: Vec<yw_app::named::NamedSummary>) -> ThreadsAnswer {
    ThreadsAnswer {
        threads: threads.into_iter().map(ThreadSummaryView::of).collect(),
    }
}

#[derive(Serialize)]
struct ThreadAnswer {
    thread: ThreadView,
    messages: Vec<MessageView>,
}

/// Shows a thread the caller may read with its messages, oldest first; a message that asks to be
/// acknowledged carries `acks`, each recipient with when they acknowledged it. Reading does not
/// mark it read.
///
/// # Errors
/// `forbidden` for an integration; `not_found` for a thread the caller may not read.
pub async fn read(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let thread = path_thread(path)?;
    let mut view = state.app.read_thread.execute(&actor, thread).await?;
    let answer = ThreadAnswer {
        thread: ThreadView::of(view.thread),
        messages: view
            .messages
            .into_iter()
            .map(|message| {
                let acks = view.acks.remove(&message.record.id);
                MessageView::in_thread(message, acks)
            })
            .collect(),
    };
    Ok(reply(StatusCode::OK, &answer))
}

#[derive(Serialize)]
struct MarkedAnswer {
    /// How many messages were unread before.
    newly_read: u64,
}

/// Marks every message of a thread the caller may read as read by them.
///
/// # Errors
/// `forbidden` for an integration; `not_found` for a thread the caller may not read.
pub async fn mark_read(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let thread = path_thread(path)?;
    let newly_read = state.app.mark_read.execute(&actor, thread).await?;
    Ok(reply(StatusCode::OK, &MarkedAnswer { newly_read }))
}

/// The body of `POST /v1/threads/read`: exactly one of `from` and `item`.
#[derive(Deserialize)]
pub struct ReadTogetherBody {
    from: Option<String>,
    item: Option<u64>,
}

/// The only author whose messages are marked read together.
const FROM_DIBS: &str = "dibs";

/// Marks many messages read by the caller at once: with `{"from": "dibs"}` every message yw wrote
/// in a conversation the caller may read, with `{"item": 12}` every message of every conversation
/// filed under that work item that the caller may read; never the caller's own. Answers how many
/// were unread.
///
/// # Errors
/// `forbidden` for an integration; `not_found` for an unknown item; `invalid_request` for a body
/// that names neither or both, or a `from` other than `dibs`.
pub async fn mark_read_together(
    State(state): State<AppState>,
    Authed(actor): Authed,
    body: Result<Json<ReadTogetherBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let Json(body) = body?;
    let which = read_together(body.from.as_deref(), body.item)?;
    let newly_read = state.app.mark_read_together.execute(&actor, which).await?;
    Ok(reply(StatusCode::OK, &MarkedAnswer { newly_read }))
}

/// Which messages a body of `POST /v1/threads/read` names.
fn read_together(from: Option<&str>, item: Option<u64>) -> Result<ReadTogether, ApiError> {
    match (from, item) {
        (Some(_), Some(_)) => Err(ApiError::invalid_field(
            "from",
            &"name 'from' or 'item', not both",
        )),
        (Some(FROM_DIBS), None) => Ok(ReadTogether::FromDibs),
        (Some(_), None) => Err(ApiError::invalid_field(
            "from",
            &"only what yw wrote is marked read together: give \"yw\"",
        )),
        (None, Some(number)) => item_in_body("item", Some(number)).map(ReadTogether::Item),
        (None, None) => Err(ApiError::invalid_field(
            "from",
            &"name 'from' (\"yw\") or 'item'",
        )),
    }
}

fn path_thread(path: Result<Path<String>, PathRejection>) -> Result<ThreadId, ApiError> {
    let Path(id) = path?;
    thread_in_path(&id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_is_normal_unless_its_importance_is_named() {
        assert_eq!(importance(None).unwrap(), Importance::Normal);
        assert_eq!(importance(Some("urgent")).unwrap(), Importance::Urgent);
        let refused = importance(Some("loud")).unwrap_err();
        assert_eq!(refused.code(), "invalid_request");
        assert_eq!(refused.details()["field"], "importance");
    }

    #[test]
    fn messages_are_read_together_from_yw_or_by_item_never_both_nor_neither() {
        assert_eq!(
            read_together(Some("dibs"), None).unwrap(),
            ReadTogether::FromDibs
        );
        assert_eq!(
            read_together(None, Some(12)).unwrap(),
            ReadTogether::Item(ItemId(12))
        );
        for (from, item) in [
            (None, None),
            (Some("dibs"), Some(12)),
            (Some("alice"), None),
        ] {
            let refused = read_together(from, item).unwrap_err();
            assert_eq!(refused.code(), "invalid_request", "{from:?} {item:?}");
            assert_eq!(refused.details()["field"], "from");
        }
        assert_eq!(
            read_together(None, Some(0)).unwrap_err().code(),
            "not_found"
        );
    }

    #[test]
    fn a_thread_goes_to_members_or_to_the_project() {
        assert_eq!(
            addressees(Some(vec!["bob".to_owned()]), None).unwrap(),
            Addressees::Members(vec![Handle::parse("bob").unwrap()])
        );
        assert_eq!(addressees(None, Some(true)).unwrap(), Addressees::Project);
        assert_eq!(
            addressees(Some(Vec::new()), Some(false)).unwrap(),
            Addressees::Members(Vec::new())
        );
        for (to, to_project) in [
            (None, None),
            (None, Some(false)),
            (Some(vec!["bob".to_owned()]), Some(true)),
            (Some(vec!["Not A Handle".to_owned()]), None),
        ] {
            assert_eq!(
                addressees(to, to_project).unwrap_err().code(),
                "invalid_request"
            );
        }
    }
}
