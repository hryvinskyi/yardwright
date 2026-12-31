//! Who may approve and who may publish what goes to a recipient (`[[recipients]]`).

use std::collections::BTreeSet;

use thiserror::Error;

use super::RecipientDocument;
use crate::handle::Handle;
use crate::member::Role;
use crate::recipient::RecipientName;

/// Who may approve and who may publish what goes to one recipient. The default is the rule of a project
/// that names no recipient: an admin approves, and any person publishes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RecipientRule {
    approvers: Option<BTreeSet<Handle>>,
    publishers: Option<BTreeSet<Handle>>,
    second_person: bool,
}

impl RecipientRule {
    /// Whether this member may approve. An integration never may.
    pub fn may_approve(&self, member: &Handle, role: Role) -> bool {
        match &self.approvers {
            Some(named) => role.is_person() && named.contains(member),
            None => role.is_admin(),
        }
    }

    /// Whether this member may publish what was approved. An integration never may.
    pub fn may_publish(&self, member: &Handle, role: Role) -> bool {
        let named = |named: &BTreeSet<Handle>| named.contains(member);
        role.is_person() && self.publishers.as_ref().is_none_or(named)
    }

    /// Whether whoever proposed may not be the one who approves.
    pub const fn asks_a_second_person(&self) -> bool {
        self.second_person
    }

    /// The members named to approve; `None` when it is the admins.
    pub const fn approvers(&self) -> Option<&BTreeSet<Handle>> {
        self.approvers.as_ref()
    }

    /// The members named to publish; `None` when it is every person of the project.
    pub const fn publishers(&self) -> Option<&BTreeSet<Handle>> {
        self.publishers.as_ref()
    }
}

/// The recipients a project names, each with its rule.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Recipients {
    listed: Vec<(RecipientName, RecipientRule)>,
    open: RecipientRule,
}

/// The project names its recipients, and this is none of them.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("the project's settings name no recipient '{name}'; they name {}", in_a_row(.listed))]
pub struct UnknownRecipient {
    /// The name.
    pub name: RecipientName,
    /// The recipients the settings name.
    pub listed: Vec<RecipientName>,
}

fn in_a_row(names: &[RecipientName]) -> String {
    let quoted: Vec<String> = names.iter().map(|name| format!("'{name}'")).collect();
    quoted.join(", ")
}

impl Recipients {
    /// The rule for `name`. Once the project names one recipient, no other is served: a name written in
    /// another way would go around the rule of the one it means.
    ///
    /// # Errors
    /// [`UnknownRecipient`] when the project names recipients, and not this one.
    pub fn rule_for(&self, name: &RecipientName) -> Result<&RecipientRule, UnknownRecipient> {
        if self.listed.is_empty() {
            return Ok(&self.open);
        }
        let rule = self.listed.iter().find(|(listed, _)| listed == name);
        rule.map(|(_, rule)| rule).ok_or_else(|| UnknownRecipient {
            name: name.clone(),
            listed: self.listed.iter().map(|(name, _)| name.clone()).collect(),
        })
    }

    /// The one of the recipients `in_use` that `name` is only written otherwise for. While the project names
    /// none, nothing else tells such a name from a new recipient, and what goes to the two would be kept apart.
    pub fn written_otherwise<'a>(
        &self,
        name: &RecipientName,
        in_use: &'a [RecipientName],
    ) -> Option<&'a RecipientName> {
        if !self.listed.is_empty() || in_use.contains(name) {
            return None;
        }
        in_use.iter().find(|one| one.reads_like(name))
    }

    /// The recipients written back as they are written.
    pub(super) fn to_documents(&self) -> Vec<RecipientDocument> {
        let handles = |named: &BTreeSet<Handle>| named.iter().map(ToString::to_string).collect();
        self.listed
            .iter()
            .map(|(name, rule)| RecipientDocument {
                name: name.to_string(),
                approvers: rule.approvers.as_ref().map(handles).unwrap_or_default(),
                publishers: rule.publishers.as_ref().map(handles),
                second_person: rule.second_person,
            })
            .collect()
    }
}

/// Why the recipients of a settings document are refused.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum RecipientsError {
    /// The text is no name.
    #[error("recipient {number}: '{text}' is no name: 1 to 100 characters on one line")]
    Name {
        /// The recipient's position, counting from 1.
        number: usize,
        /// The text as written.
        text: String,
    },
    /// A person would take two names for one.
    #[error("recipients: '{first}' and '{second}' read the same")]
    ReadTheSame {
        /// The name that stands first.
        first: RecipientName,
        /// The other.
        second: RecipientName,
    },
    /// Nobody is named to approve.
    #[error("recipient '{recipient}': approvers names nobody")]
    NoApprovers {
        /// The recipient.
        recipient: RecipientName,
    },
    /// The list of publishers is there and empty.
    #[error(
        "recipient '{recipient}': publishers names nobody; without the key any person of the project publishes"
    )]
    NoPublishers {
        /// The recipient.
        recipient: RecipientName,
    },
    /// An approver or a publisher is not a handle.
    #[error("recipient '{recipient}': '{text}' is not a member's handle")]
    Member {
        /// The recipient.
        recipient: RecipientName,
        /// The text as written.
        text: String,
    },
}

/// Validates the recipients as written.
pub(super) fn parse_recipients(
    written: &[RecipientDocument],
) -> Result<Recipients, RecipientsError> {
    let mut listed: Vec<(RecipientName, RecipientRule)> = Vec::with_capacity(written.len());
    for (index, document) in written.iter().enumerate() {
        let name = RecipientName::parse(&document.name).map_err(|_| RecipientsError::Name {
            number: index + 1,
            text: document.name.clone(),
        })?;
        if let Some((first, _)) = listed.iter().find(|(known, _)| known.reads_like(&name)) {
            return Err(RecipientsError::ReadTheSame {
                first: first.clone(),
                second: name,
            });
        }
        let approvers = members(&name, &document.approvers)?;
        if approvers.is_empty() {
            return Err(RecipientsError::NoApprovers { recipient: name });
        }
        let publishers = document
            .publishers
            .as_ref()
            .map(|written| members(&name, written))
            .transpose()?;
        if publishers.as_ref().is_some_and(BTreeSet::is_empty) {
            return Err(RecipientsError::NoPublishers { recipient: name });
        }
        let rule = RecipientRule {
            approvers: Some(approvers),
            publishers,
            second_person: document.second_person,
        };
        listed.push((name, rule));
    }
    Ok(Recipients {
        listed,
        open: RecipientRule::default(),
    })
}

fn members(
    recipient: &RecipientName,
    written: &[String],
) -> Result<BTreeSet<Handle>, RecipientsError> {
    let member = |text: &String| {
        Handle::parse(text).map_err(|_| RecipientsError::Member {
            recipient: recipient.clone(),
            text: text.clone(),
        })
    };
    written.iter().map(member).collect()
}

#[cfg(test)]
#[path = "recipients_tests.rs"]
mod tests;
