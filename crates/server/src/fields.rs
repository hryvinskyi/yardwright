//! Turning the raw fields of a request into the values the use cases take, each refusal naming the
//! field at fault.

use std::collections::BTreeSet;
use std::fmt::Display;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer};
use serde_json::Value;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use yw_app::AppError;
use yw_app::error::Missing;
use yw_app::use_cases::EventCursor;
use yw_domain::ids::{
    ActionId, ConflictId, EventId, FileId, GrantId, HoldId, InvitationId, ItemId, MessageId,
    NoteId, ProposalId, RunAskId, RunOrderId, SessionId, SetupAskId, ThreadId,
};
use yw_domain::label::LabelName;
use yw_domain::member::{PersonRole, Role};
use yw_domain::report::MachineId;
use yw_domain::run::RunKey;
use yw_domain::run::listener::RunMachine;
use yw_domain::run::view::PictureDigest;
use yw_domain::session::{CheckoutToken, HostName};

use crate::error::ApiError;

/// The largest number a record id may be: ids lie in `1..=i64::MAX`.
pub const MAX_RECORD_ID: u64 = i64::MAX.unsigned_abs();

/// The rule an id follows.
const RECORD_ID_RULE: &str = "an id is a whole number from 1 to 9223372036854775807";

/// The field's value, or the refusal saying it is required.
///
/// # Errors
/// [`ApiError::missing_field`] when it is absent.
pub fn required<T>(field: &str, value: Option<T>) -> Result<T, ApiError> {
    value.ok_or_else(|| ApiError::missing_field(field))
}

/// The field's text parsed by `parse`, or the refusal naming the field and the rule it broke.
///
/// # Errors
/// [`ApiError::invalid_field`] when `parse` refuses the text.
pub fn parse<T, E: Display>(
    field: &str,
    text: &str,
    parse: impl FnOnce(&str) -> Result<T, E>,
) -> Result<T, ApiError> {
    parse(text).map_err(|reason| ApiError::invalid_field(field, &reason))
}

/// A field a body may set to `null`: absent is `None`, `null` is `Some(None)`.
///
/// # Errors
/// Those of reading a `T`.
pub fn nullable<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> Result<Option<Option<T>>, D::Error> {
    Option::<T>::deserialize(deserializer).map(Some)
}

/// The field's JSON read as a `T`, or the refusal naming the field and `rule`, the shape it is to have.
/// What the reading said of it names types of this program, so it goes to the log.
///
/// # Errors
/// [`ApiError::invalid_field`] when the value has another shape or breaks a rule of a part of it.
pub fn shaped<T: DeserializeOwned>(field: &str, value: Value, rule: &str) -> Result<T, ApiError> {
    serde_json::from_value(value).map_err(|error| {
        tracing::debug!(field, %error, "a field was refused");
        ApiError::invalid_field(field, &rule)
    })
}

/// The required field's text parsed by `parse`.
///
/// # Errors
/// As [`required`] and [`parse`].
pub fn parse_required<T, E: Display>(
    field: &str,
    text: Option<&str>,
    parse_text: impl FnOnce(&str) -> Result<T, E>,
) -> Result<T, ApiError> {
    parse(field, required(field, text)?, parse_text)
}

/// The optional field's text parsed by `parse`; text that is empty or only whitespace counts as
/// absent.
///
/// # Errors
/// As [`parse`], for text that is not blank.
pub fn parse_unless_blank<T, E: Display>(
    field: &str,
    text: Option<&str>,
    parse_text: impl FnOnce(&str) -> Result<T, E>,
) -> Result<Option<T>, ApiError> {
    text.filter(|text| !text.trim().is_empty())
        .map(|text| parse(field, text, parse_text))
        .transpose()
}

/// The labels a field lists by their names.
///
/// # Errors
/// As [`parse`], for a text that is no name of a label.
pub fn label_names(field: &str, names: &[String]) -> Result<BTreeSet<LabelName>, ApiError> {
    names
        .iter()
        .map(|text| parse(field, text, LabelName::parse))
        .collect()
}

/// A number that can be a record's id: ids lie in `1..=i64::MAX`, so anything else names no record.
fn record_id(number: u64) -> Option<u64> {
    (1..=MAX_RECORD_ID).contains(&number).then_some(number)
}

/// The record a field names by its number.
///
/// # Errors
/// [`ApiError::invalid_field`] for a number that is no id.
pub fn record_in_field<T>(field: &str, number: u64, record: fn(u64) -> T) -> Result<T, ApiError> {
    let number = record_id(number).map(record);
    number.ok_or_else(|| ApiError::invalid_field(field, &RECORD_ID_RULE))
}

/// The record a path segment names by its id. Text that is not an id names none, and the refusal calls
/// it `what`.
fn record_in_path<T>(text: &str, record: fn(u64) -> T, what: &str) -> Result<T, ApiError> {
    let number = text.parse::<u64>().ok().and_then(record_id);
    number.map(record).ok_or_else(|| {
        let missing = format!("there is no {what} '{text}'");
        ApiError::new(axum::http::StatusCode::NOT_FOUND, "not_found", &missing)
    })
}

/// A role by the name it has in every answer.
///
/// # Errors
/// The rule a text that is no role breaks.
pub fn parse_role(text: &str) -> Result<Role, &'static str> {
    match text {
        "admin" => Ok(Role::Admin),
        "member" => Ok(Role::Member),
        "importer" => Ok(Role::Importer),
        _ => Err("a role is admin, member or importer"),
    }
}

/// A role of a person by the name it has in every answer.
///
/// # Errors
/// The rule a text that is no role of a person breaks.
pub fn parse_person_role(text: &str) -> Result<PersonRole, &'static str> {
    match text {
        "admin" => Ok(PersonRole::Admin),
        "member" => Ok(PersonRole::Member),
        _ => Err("the role of a person is admin or member"),
    }
}

/// The invitation a path segment names. Text that is not an id names no invitation.
///
/// # Errors
/// The not-found refusal for text that is not an id.
pub fn invitation_in_path(text: &str) -> Result<InvitationId, ApiError> {
    record_in_path(text, InvitationId, "invitation")
}

/// The conflict in a document that a path segment names. Text that is not an id names no conflict.
///
/// # Errors
/// The not-found refusal for text that is not an id.
pub fn conflict_in_path(text: &str) -> Result<ConflictId, ApiError> {
    record_in_path(text, ConflictId, "conflict in a document")
}

/// The proposal a path segment names. Text that is not an id names no proposal.
///
/// # Errors
/// The not-found refusal for text that is not an id.
pub fn proposal_in_path(text: &str) -> Result<ProposalId, ApiError> {
    record_in_path(text, ProposalId, "proposal of a candidate")
}

/// The item a path segment names. Text that is not an id names no item.
///
/// # Errors
/// The not-found refusal for text that is not an id.
pub fn item_in_path(text: &str) -> Result<ItemId, ApiError> {
    record_in_path(text, ItemId, "work item")
}

/// The tracker action a path segment names. Text that is not an id names no action.
///
/// # Errors
/// The not-found refusal for text that is not an id.
pub fn action_in_path(text: &str) -> Result<ActionId, ApiError> {
    record_in_path(text, ActionId, "tracker action")
}

/// The hold a path segment names. Text that is not an id names no hold.
///
/// # Errors
/// The not-found refusal for text that is not an id.
pub fn hold_in_path(text: &str) -> Result<HoldId, ApiError> {
    record_in_path(text, HoldId, "hold")
}

/// The note a path segment names. Text that is not an id names no note.
///
/// # Errors
/// The not-found refusal for text that is not an id.
pub fn note_in_path(text: &str) -> Result<NoteId, ApiError> {
    record_in_path(text, NoteId, "note")
}

/// The file a path segment names. Text that is not an id names no file.
///
/// # Errors
/// The not-found refusal for text that is not an id.
pub fn file_in_path(text: &str) -> Result<FileId, ApiError> {
    record_in_path(text, FileId, "file")
}

/// The files a field of a body names by their ids.
///
/// # Errors
/// The refusal naming the field, for a number that is no id.
pub fn files_in_body(field: &str, numbers: &[u64]) -> Result<Vec<FileId>, ApiError> {
    let files = numbers
        .iter()
        .map(|number| record_id(*number).map(FileId).ok_or(RECORD_ID_RULE));
    files
        .collect::<Result<_, _>>()
        .map_err(|rule| ApiError::invalid_field(field, &rule))
}

/// The moment a text in RFC 3339 names, among those a record can hold.
///
/// # Errors
/// What the text should be.
pub fn time_in_body(text: &str) -> Result<OffsetDateTime, &'static str> {
    OffsetDateTime::parse(text, &Rfc3339)
        .ok()
        .filter(|at| can_be_kept(*at))
        .ok_or("it is a time in RFC 3339, from the year 1678 to 2261")
}

/// Whether a record can hold the moment: it is kept as a count of nanoseconds from 1970.
pub fn can_be_kept(at: OffsetDateTime) -> bool {
    i64::try_from(at.unix_timestamp_nanos()).is_ok()
}

/// The run a path segment names, in the form of the keys yw makes.
///
/// # Errors
/// [`ApiError::invalid_field`] for any other text.
pub fn run_in_path(text: &str) -> Result<RunKey, ApiError> {
    parse("run", text, made_run)
}

/// The picture of a run a path segment names. Text that is no digest names none.
///
/// # Errors
/// The not-found refusal for text that is not a SHA-256 in lowercase hexadecimal digits.
pub fn picture_in_path(text: &str) -> Result<PictureDigest, ApiError> {
    PictureDigest::parse(text).map_err(|_| {
        let missing = format!("there is no picture '{text}' of that run");
        ApiError::new(axum::http::StatusCode::NOT_FOUND, "not_found", &missing)
    })
}

/// The run a text names, in the form of the keys yw makes.
///
/// # Errors
/// What the text should be.
pub fn made_run(text: &str) -> Result<RunKey, &'static str> {
    RunKey::parse(text)
        .ok()
        .filter(RunKey::is_made)
        .ok_or("a run's key is 'r-' and 12 lowercase hexadecimal digits")
}

/// The checkout a path segment names.
///
/// # Errors
/// [`ApiError::invalid_field`] for text that is no checkout token.
pub fn checkout_in_path(text: &str) -> Result<CheckoutToken, ApiError> {
    parse("checkout", text, CheckoutToken::parse)
}

/// The run order a path segment names. Text that is not an id names none of the caller's.
///
/// # Errors
/// The not-found refusal for text that is not an id.
pub fn run_order_in_path(text: &str) -> Result<RunOrderId, ApiError> {
    record_in_path(text, RunOrderId, "run order")
}

/// What was asked of the machine of a run under the id a path segment names. Text that is not an id
/// names nothing of the caller's.
///
/// # Errors
/// The not-found refusal for text that is not an id.
pub fn run_ask_in_path(text: &str) -> Result<RunAskId, ApiError> {
    record_in_path(text, RunAskId, "ask of a run")
}

/// What was asked of the setup of a machine under the id a path segment names. Text that is not an id
/// names nothing of the caller's.
///
/// # Errors
/// The not-found refusal for text that is not an id.
pub fn setup_ask_in_path(text: &str) -> Result<SetupAskId, ApiError> {
    record_in_path(text, SetupAskId, "ask of a setup")
}

/// The field `machine` of a body: the machine a run works on, or a listening checkout is on.
#[derive(Deserialize)]
pub struct MachineBody {
    id: Option<String>,
    host: Option<String>,
}

impl MachineBody {
    /// The machine it names.
    ///
    /// # Errors
    /// The refusal naming `machine.id` or `machine.host`, absent or malformed.
    pub fn machine(&self) -> Result<RunMachine, ApiError> {
        Ok(RunMachine {
            id: parse_required("machine.id", self.id.as_deref(), MachineId::parse)?,
            host: parse_required("machine.host", self.host.as_deref(), HostName::parse)?,
        })
    }
}

/// The grant a path segment names. Text that is not an id names no grant.
///
/// # Errors
/// The not-found refusal for text that is not an id.
pub fn grant_in_path(text: &str) -> Result<GrantId, ApiError> {
    record_in_path(text, GrantId, "grant")
}

/// The thread a path segment names. Text that is not an id names no thread.
///
/// # Errors
/// The not-found refusal for text that is not an id.
pub fn thread_in_path(text: &str) -> Result<ThreadId, ApiError> {
    record_in_path(text, ThreadId, "thread")
}

/// The session a path segment names. Text that is not an id names none of the caller's sessions.
///
/// # Errors
/// The not-found refusal for text that is not an id.
pub fn session_in_path(text: &str) -> Result<SessionId, ApiError> {
    record_in_path(text, SessionId, "session")
}

/// The message a path names; text that is not an id names no message.
///
/// # Errors
/// The not-found refusal for text that is not an id.
pub fn message_in_path(text: &str) -> Result<MessageId, ApiError> {
    record_in_path(text, MessageId, "message")
}

/// A record id written in a query string or a header.
///
/// # Errors
/// The rule an id follows, for text that is not one.
pub fn record_id_text(text: &str) -> Result<u64, &'static str> {
    text.trim()
        .parse::<u64>()
        .ok()
        .and_then(record_id)
        .ok_or(RECORD_ID_RULE)
}

/// A position in the event log as a client writes it: the id of the last event it has, or `0`
/// for none yet, so reading starts at the first event.
///
/// # Errors
/// The rule a cursor follows, for text that is not one.
pub fn event_cursor(text: &str) -> Result<EventCursor, &'static str> {
    const RULE: &str = "a cursor is the id of an event, or 0 for the start of the log";
    match text.trim().parse::<u64>() {
        Ok(0) => Ok(EventCursor::Start),
        Ok(number) => record_id(number)
            .map(|id| EventCursor::After(EventId(id)))
            .ok_or(RULE),
        Err(_) => Err(RULE),
    }
}

/// A yes-or-no switch of a query string: `true`/`1` or `false`/`0`.
///
/// # Errors
/// The rule a switch follows, for any other text.
pub fn switch(text: &str) -> Result<bool, &'static str> {
    match text {
        "true" | "1" => Ok(true),
        "false" | "0" => Ok(false),
        _ => Err("a switch is true, false, 1 or 0"),
    }
}

/// The session a body names. A number outside the id range names none of the caller's sessions.
///
/// # Errors
/// [`ApiError::missing_field`] when absent; the not-found refusal for a number no id can have.
pub fn session_in_body(field: &str, value: Option<u64>) -> Result<SessionId, ApiError> {
    let number = required(field, value)?;
    record_id(number)
        .map(SessionId)
        .ok_or_else(|| AppError::NotFound(Missing::Session(SessionId(number))).into())
}

/// The event a body names.
///
/// # Errors
/// [`ApiError::invalid_field`] for a number no id can have.
pub fn event_in_body(field: &str, number: u64) -> Result<EventId, ApiError> {
    record_id(number)
        .map(EventId)
        .ok_or_else(|| ApiError::invalid_field(field, &"it names no event"))
}

/// The message a body names.
///
/// # Errors
/// [`ApiError::invalid_field`] for a number no id can have.
pub fn message_in_body(field: &str, number: u64) -> Result<MessageId, ApiError> {
    record_id(number)
        .map(MessageId)
        .ok_or_else(|| ApiError::invalid_field(field, &"it names no message"))
}

/// The item a body names. A number outside the id range names no item.
///
/// # Errors
/// [`ApiError::missing_field`] when absent; the not-found refusal for a number no id can have.
pub fn item_in_body(field: &str, value: Option<u64>) -> Result<ItemId, ApiError> {
    let number = required(field, value)?;
    record_id(number)
        .map(ItemId)
        .ok_or_else(|| AppError::NotFound(Missing::Item(ItemId(number))).into())
}

/// The conversation a body names. A number outside the id range names no conversation.
///
/// # Errors
/// [`ApiError::missing_field`] when absent; the not-found refusal for a number no id can have.
pub fn thread_in_body(field: &str, value: Option<u64>) -> Result<ThreadId, ApiError> {
    let number = required(field, value)?;
    record_id(number)
        .map(ThreadId)
        .ok_or_else(|| AppError::NotFound(Missing::Thread(ThreadId(number))).into())
}

#[cfg(test)]
mod tests {
    use axum::http::StatusCode;

    use yw_domain::item::Title;

    use super::*;

    #[test]
    fn ids_outside_the_range_name_nothing() {
        assert_eq!(item_in_path("7").unwrap(), ItemId(7));
        assert_eq!(
            item_in_path(&i64::MAX.to_string()).unwrap(),
            ItemId(MAX_RECORD_ID)
        );
        for text in ["0", "9223372036854775808", "-1", "abc", "", "1.5"] {
            let error = item_in_path(text).unwrap_err();
            assert_eq!(
                (error.status(), error.code()),
                (StatusCode::NOT_FOUND, "not_found")
            );
        }
        assert!(grant_in_path("0").is_err());
        assert_eq!(grant_in_path("3").unwrap(), GrantId(3));
    }

    #[test]
    fn a_body_id_is_required_and_in_range() {
        assert_eq!(
            session_in_body("session_id", Some(4)).unwrap(),
            SessionId(4)
        );
        assert_eq!(
            session_in_body("session_id", None).unwrap_err().code(),
            "invalid_request"
        );
        assert_eq!(
            session_in_body("session_id", Some(0)).unwrap_err().code(),
            "not_found"
        );
        assert_eq!(
            item_in_body("item", Some(u64::MAX)).unwrap_err().code(),
            "not_found"
        );
    }

    #[test]
    fn a_cursor_is_an_event_id_or_zero() {
        assert_eq!(event_cursor("0"), Ok(EventCursor::Start));
        assert_eq!(event_cursor("12"), Ok(EventCursor::After(EventId(12))));
        assert_eq!(event_cursor(" 12 "), Ok(EventCursor::After(EventId(12))));
        assert_eq!(
            event_cursor(&i64::MAX.to_string()),
            Ok(EventCursor::After(EventId(MAX_RECORD_ID)))
        );
        for text in ["", "-1", "abc", "1.5", "9223372036854775808", "0x10"] {
            assert!(event_cursor(text).is_err(), "{text:?}");
        }
    }

    #[test]
    fn switches_and_query_ids_follow_their_rules() {
        assert_eq!(switch("true"), Ok(true));
        assert_eq!(switch("1"), Ok(true));
        assert_eq!(switch("false"), Ok(false));
        assert_eq!(switch("0"), Ok(false));
        assert!(switch("yes").is_err());
        assert_eq!(record_id_text("7"), Ok(7));
        assert!(record_id_text("0").is_err());
        assert_eq!(thread_in_path("5").unwrap(), ThreadId(5));
        assert_eq!(thread_in_path("x").unwrap_err().code(), "not_found");
        assert_eq!(message_in_path("9").unwrap(), MessageId(9));
        assert_eq!(session_in_path("4").unwrap(), SessionId(4));
        assert_eq!(session_in_path("0").unwrap_err().code(), "not_found");
        assert_eq!(session_in_path("me").unwrap_err().code(), "not_found");
        assert_eq!(message_in_path("0").unwrap_err().code(), "not_found");
    }

    #[test]
    fn a_refused_value_names_its_field_and_rule() {
        let error = parse_required("title", Some("   "), Title::parse).unwrap_err();
        assert_eq!(error.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            error.message(),
            "The field 'title' is not valid: a title is 1 to 200 characters with no control characters."
        );
        assert_eq!(error.details()["field"], "title");
        let missing = parse_required("title", None, Title::parse).unwrap_err();
        assert_eq!(missing.message(), "The field 'title' is required.");
    }

    #[test]
    fn every_role_has_its_name() {
        for role in [Role::Admin, Role::Member, Role::Importer] {
            let name = serde_json::to_value(role).unwrap();
            assert_eq!(parse_role(name.as_str().unwrap()), Ok(role));
        }
        assert!(parse_role("Admin").is_err());
        assert!(parse_role("").is_err());
    }
}
