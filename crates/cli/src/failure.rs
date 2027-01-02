//! Why a command did not do what it was asked, and the exit status that says so: `1` refused
//! (another member is in the way, a forbidden action), `2` usage or configuration, `3` the server,
//! or the host process of `yw secret`, could not be reached or gave no decision — or, for a command
//! that runs another program, the status that program ended with.

use std::process::ExitCode;

use yw_client::credentials::CredentialError;
use yw_client::{ClientError, ErrorDetails};

/// The class of a failure, which decides the exit status.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The service refused: a conflict, a hold, a forbidden action.
    Refused,
    /// The command line or the configuration is wrong.
    Config,
    /// The server, or the host process of `yw secret`, could not be reached, was too slow, or
    /// answered something this client does not understand.
    Unreachable,
    /// A command yw ran ended with this status, which yw exits with.
    Passed(u8),
}

/// A failure of a command: its class, a stable code, and a sentence for the person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    /// The class.
    pub kind: Kind,
    /// The stable code.
    pub code: String,
    /// The sentence.
    pub message: String,
    /// The sentence for anyone who is not at this machine, where the other one holds what must not
    /// leave it: what a program printed, or what the person wrote in their own settings.
    pub told: Option<String>,
    /// What the server's refusal names — the holder, their item, the area — for a caller that
    /// reads them as data; `None` for a failure the server did not refuse.
    pub details: Option<Box<ErrorDetails>>,
    /// Whether the command already printed its answer, so only the sentence is left to print.
    pub answered: bool,
    /// Whether it is certain that nothing was done, though no answer arrived.
    pub is_undone: bool,
}

impl Failure {
    /// A configuration or usage failure.
    pub fn config(code: &str, message: impl Into<String>) -> Self {
        Self {
            kind: Kind::Config,
            code: code.to_owned(),
            message: message.into(),
            told: None,
            details: None,
            answered: false,
            is_undone: false,
        }
    }

    /// A refusal decided by this client.
    pub fn refused(code: &str, message: impl Into<String>) -> Self {
        Self {
            kind: Kind::Refused,
            code: code.to_owned(),
            message: message.into(),
            told: None,
            details: None,
            answered: false,
            is_undone: false,
        }
    }

    /// What was to be asked could not be reached.
    pub fn unreachable(code: &str, message: impl Into<String>) -> Self {
        Self {
            kind: Kind::Unreachable,
            code: code.to_owned(),
            message: message.into(),
            told: None,
            details: None,
            answered: false,
            is_undone: false,
        }
    }

    /// A command yw ran ended with a status other than success; `message` says what yw did
    /// about it.
    pub fn passed(status: u8, message: impl Into<String>) -> Self {
        Self {
            kind: Kind::Passed(status),
            code: "command_failed".to_owned(),
            message: message.into(),
            told: None,
            details: None,
            answered: true,
            is_undone: false,
        }
    }

    /// The same failure, marked as coming after the command printed its answer.
    #[must_use]
    pub fn after_answer(mut self) -> Self {
        self.answered = true;
        self
    }

    /// The same failure, where it is certain that nothing was done.
    #[must_use]
    pub fn with_nothing_done(mut self) -> Self {
        self.is_undone = true;
        self
    }

    /// The same failure, of which only `said` may leave this machine.
    #[must_use]
    pub fn telling(mut self, said: impl Into<String>) -> Self {
        self.told = Some(said.into());
        self
    }

    /// The same failure with a `sentence` more, which may leave this machine.
    #[must_use]
    pub fn followed_by(mut self, sentence: &str) -> Self {
        self.message = format!("{} {sentence}", self.message);
        self.told = self.told.map(|told| format!("{told} {sentence}"));
        self
    }

    /// The exit status of the class.
    pub fn exit_code(&self) -> ExitCode {
        ExitCode::from(match self.kind {
            Kind::Refused => 1,
            Kind::Config => 2,
            Kind::Unreachable => 3,
            Kind::Passed(status) => status,
        })
    }
}

impl From<CredentialError> for Failure {
    fn from(error: CredentialError) -> Self {
        Self::config("credentials", sentence(&error.to_string()))
    }
}

impl From<ClientError> for Failure {
    fn from(error: ClientError) -> Self {
        let code = error.code().to_owned();
        let kind = if error.is_unavailable() {
            Kind::Unreachable
        } else if matches!(error, ClientError::Unauthorized { .. }) {
            Kind::Config
        } else {
            Kind::Refused
        };
        let mut message = sentence(&error.to_string());
        let details = error.details();
        if let Some(holder) = details.and_then(|details| details.holder.as_ref())
            && !message.contains(holder.as_str())
        {
            if code == "wide_overlap" {
                message.push_str(&format!(" It is in the wide claim of {holder}"));
            } else if details.is_some_and(|details| details.waiting) {
                message.push_str(&format!(" It is waited for by {holder}"));
            } else {
                message.push_str(&format!(" It is held by {holder}"));
            }
            if let Some(details) = details {
                match (&details.item_ref, details.item) {
                    (Some(reference), _) => message.push_str(&format!(" on item {reference}")),
                    (None, Some(item)) => message.push_str(&format!(" on item {item}")),
                    (None, None) => {}
                }
            }
            message.push('.');
        }
        if code == "area_held"
            && let Some(details) = details
            && !details.waiting
            && let (Some(holder), Some(area)) = (&details.holder, &details.area)
        {
            message.push_str(&format!(
                " Leave {area} out of your claim and ask {holder} for a grant there: yw ask-grant <your item> --area {area} (MCP: yw_ask_grant)."
            ));
        }
        if kind == Kind::Config {
            message.push_str(" Sign in again with yw login.");
        }
        Self {
            kind,
            code,
            message,
            told: None,
            details: details
                .filter(|details| **details != ErrorDetails::default())
                .map(|details| Box::new(details.clone())),
            answered: false,
            is_undone: false,
        }
    }
}

/// The text with a capital first letter and a full stop at its end.
pub fn sentence(text: &str) -> String {
    let mut chars = text.trim().chars();
    let mut out: String = match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    };
    if !out.ends_with(['.', '!', '?']) {
        out.push('.');
    }
    out
}

#[cfg(test)]
mod tests {
    use yw_client::ErrorDetails;

    use super::*;

    fn refused(status: u16) -> ClientError {
        ClientError::Refused {
            status,
            code: "x".to_owned(),
            message: "A sentence.".to_owned(),
            details: Box::new(ErrorDetails::default()),
        }
    }

    #[test]
    fn every_client_failure_has_its_exit_status() {
        let server = "https://yw.example.com".to_owned();
        let cases = [
            (
                ClientError::Network {
                    server: server.clone(),
                },
                3,
            ),
            (
                ClientError::Timeout {
                    server: server.clone(),
                },
                3,
            ),
            (
                ClientError::Unexpected {
                    server,
                    status: 403,
                },
                3,
            ),
            (refused(503), 3),
            (
                ClientError::Unauthorized {
                    message: "The token is not valid.".to_owned(),
                },
                2,
            ),
            (
                ClientError::Conflict {
                    code: "held".to_owned(),
                    message: "Held.".to_owned(),
                    details: Box::default(),
                },
                1,
            ),
            (refused(403), 1),
            (refused(422), 1),
        ];
        for (error, status) in cases {
            let failure = Failure::from(error.clone());
            assert_eq!(failure.exit_code(), ExitCode::from(status), "{error:?}");
            assert!(failure.message.ends_with('.'), "{}", failure.message);
        }
    }

    #[test]
    fn a_conflict_names_the_member_in_the_way() {
        let failure = Failure::from(ClientError::Conflict {
            code: "held".to_owned(),
            message: "Another member holds this item.".to_owned(),
            details: Box::new(ErrorDetails {
                holder: Some("alice".parse().unwrap()),
                item: Some(yw_domain::ids::ItemId(4)),
                ..ErrorDetails::default()
            }),
        });
        assert_eq!(
            failure.message,
            "Another member holds this item. It is held by alice on item 4."
        );
        assert_eq!(
            failure
                .details
                .as_ref()
                .and_then(|d| d.holder.as_ref())
                .map(|h| h.as_str()),
            Some("alice")
        );
    }

    #[test]
    fn an_overlapping_wide_claim_names_whose_wide_claim_is_in_the_way() {
        let failure = Failure::from(ClientError::Conflict {
            code: "wide_overlap".to_owned(),
            message: "The area api:billing is already in another member's wide claim.".to_owned(),
            details: Box::new(ErrorDetails {
                holder: Some("bob".parse().unwrap()),
                item: Some(yw_domain::ids::ItemId(9)),
                ..ErrorDetails::default()
            }),
        });
        assert_eq!(
            failure.message,
            "The area api:billing is already in another member's wide claim. It is in the wide claim of bob on item 9."
        );
    }

    #[test]
    fn a_held_area_names_the_holders_item_by_its_reference() {
        let failure = Failure::from(ClientError::Conflict {
            code: "area_held".to_owned(),
            message: "The area api:billing is held by another member.".to_owned(),
            details: Box::new(ErrorDetails {
                holder: Some("alice".parse().unwrap()),
                item: Some(yw_domain::ids::ItemId(1_739_000_000_012)),
                item_ref: Some(yw_domain::item::ExternalRef::parse("gh:acme/web#12").unwrap()),
                ..ErrorDetails::default()
            }),
        });
        assert_eq!(
            failure.message,
            "The area api:billing is held by another member. It is held by alice on item gh:acme/web#12."
        );
        assert!(Failure::config("x", "Y.").details.is_none());
    }

    #[test]
    fn a_held_area_says_how_to_ask_its_holder_for_a_grant() {
        let failure = Failure::from(ClientError::Conflict {
            code: "area_held".to_owned(),
            message: "The area api:billing is held by another member.".to_owned(),
            details: Box::new(ErrorDetails {
                holder: Some("alice".parse().unwrap()),
                item: Some(yw_domain::ids::ItemId(12)),
                area: Some(yw_domain::area::QualifiedArea::parse("api:billing").unwrap()),
                ..ErrorDetails::default()
            }),
        });
        assert_eq!(
            failure.message,
            "The area api:billing is held by another member. It is held by alice on item 12. Leave api:billing out of your claim and ask alice for a grant there: yw ask-grant <your item> --area api:billing (MCP: yw_ask_grant)."
        );
    }

    #[test]
    fn an_area_another_claim_waits_for_names_who_waits_and_ones_own_wait_names_nobody() {
        let failure = Failure::from(ClientError::Conflict {
            code: "area_held".to_owned(),
            message: "The area api:billing is waited for by another member's claim #12.".to_owned(),
            details: Box::new(ErrorDetails {
                holder: Some("carol".parse().unwrap()),
                item: Some(yw_domain::ids::ItemId(12)),
                waiting: true,
                ..ErrorDetails::default()
            }),
        });
        assert_eq!(
            failure.message,
            "The area api:billing is waited for by another member's claim #12. It is waited for by carol on item 12."
        );
        let own = Failure::from(ClientError::Conflict {
            code: "area_held".to_owned(),
            message: "Your claim #12 already waits for api:billing to be handed over.".to_owned(),
            details: Box::new(ErrorDetails {
                item: Some(yw_domain::ids::ItemId(12)),
                waiting: true,
                own: true,
                ..ErrorDetails::default()
            }),
        });
        assert_eq!(
            own.message,
            "Your claim #12 already waits for api:billing to be handed over."
        );
    }

    #[test]
    fn a_refused_token_says_how_to_sign_in_again() {
        let failure = Failure::from(ClientError::Unauthorized {
            message: "The token is not valid.".to_owned(),
        });
        assert!(failure.message.ends_with("Sign in again with yw login."));
    }

    #[test]
    fn sentences_start_high_and_end_with_a_stop() {
        assert_eq!(sentence("the server is away"), "The server is away.");
        assert_eq!(sentence("Done!"), "Done!");
    }
}
