//! What a call to the server can end in other than its answer, and how a response becomes one of
//! them.
//!
//! A refusal in the server's error shape keeps its stable `code` and the sentence written for the
//! person. A response that is not in that shape — a proxy's error page, a challenge page, an
//! answer whose JSON this client cannot parse — is [`ClientError::Unexpected`]: its body is logged
//! at debug level and never shown, and every caller that fails open treats it like an unreachable
//! server.

use serde::de::{DeserializeOwned, Error as _};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};
use thiserror::Error;
use time::OffsetDateTime;

use yw_code_model::publication::Pointer;
use yw_domain::area::QualifiedArea;
use yw_domain::document::DocumentPath;
use yw_domain::handle::Handle;
use yw_domain::ids::{ItemId, VersionId};
use yw_domain::item::{ExternalRef, ItemStatus};
use yw_domain::repo::RemoteUrl;

use crate::api::{FoundItem, NoteParagraph};

/// Why a call did not give its answer.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ClientError {
    /// The server could not be reached: no connection, a broken one, a TLS failure.
    #[error("the yw server at {server} could not be reached")]
    Network {
        /// The server.
        server: String,
    },
    /// The server did not answer within the client's time limit.
    #[error("the yw server at {server} did not answer in time")]
    Timeout {
        /// The server.
        server: String,
    },
    /// The token is missing, unknown or revoked.
    #[error("{message}")]
    Unauthorized {
        /// The server's sentence.
        message: String,
    },
    /// The server serves only newer clients than this one (`426`); the sentence says how to
    /// update.
    #[error("{message}")]
    Outdated {
        /// The server's sentence.
        message: String,
    },
    /// Another member is in the way (`409`): the item or an area is held, a claim is not stale.
    #[error("{message}")]
    Conflict {
        /// The stable code (`held`, `area_held`, `not_stale`, …).
        code: String,
        /// The server's sentence.
        message: String,
        /// What the refusal names.
        details: Box<ErrorDetails>,
    },
    /// Any other refusal in the server's error shape.
    #[error("{message}")]
    Refused {
        /// The HTTP status.
        status: u16,
        /// The stable code.
        code: String,
        /// The server's sentence.
        message: String,
        /// What the refusal names.
        details: Box<ErrorDetails>,
    },
    /// The server is older than this client and has no route for what was asked: a route newer
    /// servers added was answered `404` with the sentence a server gives a path it does not serve.
    #[error(
        "the yw server at {server} is older than this client and does not serve this request; its admin can update it"
    )]
    ServerTooOld {
        /// The server.
        server: String,
    },
    /// An answer this client does not understand.
    #[error(
        "the yw server at {server} gave an answer this client does not understand (HTTP {status})"
    )]
    Unexpected {
        /// The server.
        server: String,
        /// The HTTP status.
        status: u16,
    },
}

impl ClientError {
    /// The stable code of a refusal, or the kind of failure (`network`, `timeout`, `unexpected`).
    pub fn code(&self) -> &str {
        match self {
            Self::Network { .. } => "network",
            Self::Timeout { .. } => "timeout",
            Self::Unauthorized { .. } => "unauthorized",
            Self::Unexpected { .. } => "unexpected",
            Self::Outdated { .. } => "client_too_old",
            Self::ServerTooOld { .. } => "server_too_old",
            Self::Conflict { code, .. } | Self::Refused { code, .. } => code,
        }
    }

    /// Whether the server could not give a decision: it was unreachable, too slow, failed itself,
    /// answered something this client does not understand, serves only newer clients, or is older
    /// than this client and lacks the route asked for. A caller
    /// that must never block work on the service's account treats such a failure as no decision.
    pub fn is_unavailable(&self) -> bool {
        match self {
            Self::Network { .. }
            | Self::Timeout { .. }
            | Self::Unexpected { .. }
            | Self::Outdated { .. }
            | Self::ServerTooOld { .. } => true,
            Self::Refused { status, .. } => *status >= 500,
            Self::Unauthorized { .. } | Self::Conflict { .. } => false,
        }
    }

    /// Whether the same request may be decided on a moment later: the server gave no decision, or takes no
    /// more requests from this address for now.
    pub fn may_pass(&self) -> bool {
        self.is_unavailable() || self.code() == "too_many_attempts"
    }

    /// What the refusal names, when it is one.
    pub fn details(&self) -> Option<&ErrorDetails> {
        match self {
            Self::Conflict { details, .. } | Self::Refused { details, .. } => Some(details),
            Self::Network { .. }
            | Self::Timeout { .. }
            | Self::Unauthorized { .. }
            | Self::Outdated { .. }
            | Self::ServerTooOld { .. }
            | Self::Unexpected { .. } => None,
        }
    }

    /// The same failure, read as an answer to a route newer servers added: a `not_found` that
    /// says the server has no such route, or a `method_not_allowed` from one whose route does less,
    /// is [`ClientError::ServerTooOld`]. Every other `404` — a session, an item or a member the
    /// route does not know — stays the refusal it is.
    #[must_use]
    pub(crate) fn of_newer_route(self, server: &str) -> Self {
        match &self {
            Self::Refused {
                status: 404,
                code,
                message,
                ..
            } if code == "not_found"
                && message.trim_end_matches('.').eq_ignore_ascii_case(NO_ROUTE) =>
            {
                Self::ServerTooOld {
                    server: server.to_owned(),
                }
            }
            Self::Refused {
                status: 405, code, ..
            } if code == "method_not_allowed" => Self::ServerTooOld {
                server: server.to_owned(),
            },
            Self::Network { .. }
            | Self::Timeout { .. }
            | Self::Unauthorized { .. }
            | Self::Outdated { .. }
            | Self::Conflict { .. }
            | Self::Refused { .. }
            | Self::ServerTooOld { .. }
            | Self::Unexpected { .. } => self,
        }
    }

    /// The same failure, read as an answer to a body holding a field newer servers added: a
    /// server that cannot read the body is [`ClientError::ServerTooOld`].
    #[must_use]
    pub(crate) fn of_newer_field(self, server: &str) -> Self {
        if self.is_unread_body() {
            Self::ServerTooOld {
                server: server.to_owned(),
            }
        } else {
            self
        }
    }

    /// Whether the server could not read the body of the request, as one that does not know a field of
    /// it cannot.
    pub(crate) fn is_unread_body(&self) -> bool {
        matches!(self, Self::Refused { code, .. } if code == "invalid_json")
    }

    /// A refusal the client makes itself when the server says nothing exists, such as a reference
    /// no item carries.
    pub(crate) fn not_found(message: String) -> Self {
        Self::Refused {
            status: 404,
            code: "not_found".to_owned(),
            message,
            details: Box::default(),
        }
    }
}

/// The sentence every yw server answers a path it has no route for with, under the code
/// `not_found`.
const NO_ROUTE: &str = "there is no such route";

/// What a refusal names that the caller can act on. Every field is optional; the server sends the
/// ones its refusal concerns.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorDetails {
    /// The member in the way.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holder: Option<Handle>,
    /// The item they hold.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<ItemId>,
    /// That item's reference, when it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item_ref: Option<ExternalRef>,
    /// The area concerned.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub area: Option<QualifiedArea>,
    /// Since when the holder holds it.
    #[serde(
        default,
        with = "time::serde::rfc3339::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub since: Option<OffsetDateTime>,
    /// The holder's last sign of life.
    #[serde(
        default,
        with = "time::serde::rfc3339::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub last_seen: Option<OffsetDateTime>,
    /// Until when what was refused is kept for someone else, as the server's clock says.
    #[serde(
        default,
        with = "time::serde::rfc3339::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub until: Option<OffsetDateTime>,
    /// The time the refusal names: when a project that is to be deleted is erased, or when messages were
    /// delivered.
    #[serde(
        default,
        with = "time::serde::rfc3339::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub at: Option<OffsetDateTime>,
    /// The admin who asked for the project's deletion; absent when the server's operator did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<Handle>,
    /// The state of a closed item.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<ItemStatus>,
    /// The areas an ambiguous name could mean.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub candidates: Vec<QualifiedArea>,
    /// A repository the project does not list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote: Option<RemoteUrl>,
    /// A repository the project does not list, as the request named it: an id (`api`) or a
    /// remote's path (`acme/api`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo: Option<String>,
    /// The request field at fault.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    /// Seconds to wait before trying again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_after: Option<u64>,
    /// Whether the area is in the way because another claim waits for it, rather than holds it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub waiting: bool,
    /// Whether the claim that waits for it is the caller's own.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub own: bool,
    /// The open items similar to a new one that wait for an answer, most similar first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub similar: Vec<FoundItem>,
    /// Where the target of a code graph stands, when it moved meanwhile.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub now: Option<Pointer>,
    /// Where the document lies that the refusal is about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<DocumentPath>,
    /// The version of it that the refusal names, such as the latest one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<VersionId>,
    /// Which change of several was refused, the first being 0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edit: Option<usize>,
    /// The paragraphs that are there, where the one that was named is not or is not the only one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub paragraphs: Vec<NoteParagraph>,
    /// How many more there are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left_out: Option<usize>,
    /// The headings that fit, each with those above it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub headings: Vec<Vec<String>>,
}

#[derive(Deserialize)]
struct ErrorBody {
    error: ErrorFields,
}

#[derive(Deserialize)]
struct ErrorFields {
    code: String,
    message: String,
    #[serde(default, deserialize_with = "those_read")]
    details: ErrorDetails,
}

/// The details of a refusal without those in a shape that this client does not read. Its code and its
/// sentence hold without them.
fn those_read<'de, D: Deserializer<'de>>(from: D) -> Result<ErrorDetails, D::Error> {
    let mut details = Map::deserialize(from)?;
    details.retain(|name, value| {
        let alone = Map::from_iter([(name.clone(), value.clone())]);
        ErrorDetails::deserialize(Value::Object(alone)).is_ok()
    });
    ErrorDetails::deserialize(Value::Object(details)).map_err(D::Error::custom)
}

/// A response as the client received it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Response<'a> {
    /// The server it came from, for the sentences of failures.
    pub server: &'a str,
    /// The HTTP status.
    pub status: u16,
    /// The `Content-Type` header.
    pub content_type: Option<&'a str>,
    /// The body.
    pub body: &'a [u8],
}

/// The answer a response carries, or why it carries none. A `204` with an empty body carries the
/// unit answer, and no other.
///
/// # Errors
/// The [`ClientError`] the response stands for.
pub(crate) fn decode<T: DeserializeOwned>(response: Response<'_>) -> Result<T, ClientError> {
    let unexpected = || {
        tracing::debug!(
            status = response.status,
            content_type = ?response.content_type,
            body = %String::from_utf8_lossy(response.body),
            "an answer is not in a shape this client reads"
        );
        ClientError::Unexpected {
            server: response.server.to_owned(),
            status: response.status,
        }
    };
    if response.status == 204 && response.body.is_empty() {
        return serde_json::from_slice(b"null").map_err(|_| unexpected());
    }
    if !is_json(response.content_type) {
        return Err(unexpected());
    }
    if (200..300).contains(&response.status) {
        return serde_json::from_slice(response.body).map_err(|_| unexpected());
    }
    let ErrorBody { error } = serde_json::from_slice(response.body).map_err(|_| unexpected())?;
    Err(match response.status {
        401 => ClientError::Unauthorized {
            message: error.message,
        },
        426 => ClientError::Outdated {
            message: error.message,
        },
        409 => ClientError::Conflict {
            code: error.code,
            message: error.message,
            details: Box::new(error.details),
        },
        status => ClientError::Refused {
            status,
            code: error.code,
            message: error.message,
            details: Box::new(error.details),
        },
    })
}

/// The stable code of a refusal in the server's error shape; `None` for any other body.
pub(crate) fn refusal_code(body: &[u8]) -> Option<String> {
    serde_json::from_slice::<ErrorBody>(body)
        .ok()
        .map(|body| body.error.code)
}

fn is_json(content_type: Option<&str>) -> bool {
    content_type
        .and_then(|value| value.split(';').next())
        .is_some_and(|mime| mime.trim().eq_ignore_ascii_case("application/json"))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::api::Heartbeat;

    const SERVER: &str = "https://yw.example.com";

    fn response<'a>(status: u16, content_type: Option<&'a str>, body: &'a [u8]) -> Response<'a> {
        Response {
            server: SERVER,
            status,
            content_type,
            body,
        }
    }

    fn error_body(status: u16, code: &str, details: serde_json::Value) -> ClientError {
        let body = json!({"error": {"code": code, "message": "A sentence.", "details": details}})
            .to_string();
        decode::<Heartbeat>(response(status, Some("application/json"), body.as_bytes()))
            .unwrap_err()
    }

    #[test]
    fn a_success_is_parsed_into_its_type() {
        let answer: Heartbeat = decode(response(
            200,
            Some("application/json; charset=utf-8"),
            br#"{"refreshed":[1,2]}"#,
        ))
        .unwrap();
        assert_eq!(answer.refreshed.len(), 2);
    }

    #[test]
    fn an_html_page_is_unexpected_whatever_its_status() {
        for status in [200, 403, 502, 503] {
            let error = decode::<Heartbeat>(response(
                status,
                Some("text/html; charset=UTF-8"),
                b"<html><title>Just a moment...</title></html>",
            ))
            .unwrap_err();
            assert_eq!(
                error,
                ClientError::Unexpected {
                    server: SERVER.to_owned(),
                    status
                }
            );
            assert!(error.is_unavailable());
            assert!(!error.to_string().contains("Just a moment"));
        }
    }

    #[test]
    fn json_outside_the_shapes_is_unexpected() {
        for (status, body) in [
            (200, r#"{"refreshed": "soon"}"#),
            (403, r#"{"message": "denied"}"#),
            (500, "not json"),
        ] {
            let error =
                decode::<Heartbeat>(response(status, Some("application/json"), body.as_bytes()))
                    .unwrap_err();
            assert!(
                matches!(error, ClientError::Unexpected { .. }),
                "{status} {body}"
            );
        }
        let no_type = decode::<Heartbeat>(response(200, None, br#"{"refreshed":[]}"#));
        assert!(matches!(no_type, Err(ClientError::Unexpected { .. })));
    }

    #[test]
    fn refusals_keep_their_code_sentence_and_details() {
        let conflict = error_body(
            409,
            "area_held",
            json!({"area": "api:billing", "holder": "bob", "item": 4}),
        );
        let ClientError::Conflict {
            code,
            message,
            details,
        } = &conflict
        else {
            panic!("{conflict:?}");
        };
        assert_eq!(
            (code.as_str(), message.as_str()),
            ("area_held", "A sentence.")
        );
        assert_eq!(details.holder.as_ref().map(Handle::as_str), Some("bob"));
        assert_eq!(details.item, Some(ItemId(4)));
        assert!(!conflict.is_unavailable());

        // The server gives another shape to a name that this client knows from elsewhere.
        for unread in [
            json!({"now": "admin", "holder": "bob"}),
            json!({"candidates": ["4f2a"], "holder": "bob"}),
        ] {
            let conflict = error_body(409, "role_changed_meanwhile", unread);
            let ClientError::Conflict { code, details, .. } = &conflict else {
                panic!("{conflict:?}");
            };
            assert_eq!(code, "role_changed_meanwhile");
            assert_eq!(details.holder.as_ref().map(Handle::as_str), Some("bob"));
        }

        let forbidden = error_body(403, "not_holder", json!({"holder": "bob"}));
        assert!(matches!(
            forbidden,
            ClientError::Refused { status: 403, .. }
        ));
        assert_eq!(forbidden.code(), "not_holder");
        assert!(!forbidden.is_unavailable());

        let unauthorized = error_body(401, "unauthorized", json!({}));
        assert_eq!(
            unauthorized,
            ClientError::Unauthorized {
                message: "A sentence.".to_owned()
            }
        );

        let failing = error_body(503, "timeout", json!({}));
        assert!(failing.is_unavailable());
    }

    #[test]
    fn a_route_the_server_lacks_is_a_server_too_old_and_any_other_not_found_stays_a_refusal() {
        let no_route = error_body(404, "not_found", json!({}));
        let ClientError::Refused { .. } = &no_route else {
            panic!("{no_route:?}");
        };
        let body = json!({"error": {"code": "not_found", "message": "there is no such route"}})
            .to_string();
        let too_old = decode::<Heartbeat>(response(404, Some("application/json"), body.as_bytes()))
            .unwrap_err()
            .of_newer_route(SERVER);
        assert_eq!(
            too_old,
            ClientError::ServerTooOld {
                server: SERVER.to_owned()
            }
        );
        assert_eq!(too_old.code(), "server_too_old");
        assert!(too_old.is_unavailable());
        assert!(too_old.to_string().contains("older than this client"));
        let unknown_item = error_body(404, "not_found", json!({})).of_newer_route(SERVER);
        assert!(
            matches!(unknown_item, ClientError::Refused { status: 404, .. }),
            "a work item the server does not know is no sign of its age: {unknown_item:?}"
        );
        let conflict = error_body(409, "worktree_not_held", json!({})).of_newer_route(SERVER);
        assert_eq!(conflict.code(), "worktree_not_held");
    }

    #[test]
    fn a_server_that_serves_only_newer_clients_gives_no_decision_and_says_how_to_update() {
        let outdated = error_body(426, "client_too_old", json!({"min_client": "0.4.0"}));
        assert_eq!(
            outdated,
            ClientError::Outdated {
                message: "A sentence.".to_owned()
            }
        );
        assert!(outdated.is_unavailable());
        assert_eq!(outdated.code(), "client_too_old");
        let page = decode::<Heartbeat>(response(426, Some("text/html"), b"<html></html>"));
        assert!(matches!(
            page,
            Err(ClientError::Unexpected { status: 426, .. })
        ));
    }
}
