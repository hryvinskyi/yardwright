//! A member of a project: what they may do, the name they are shown by, and their login elsewhere.

use serde::{Deserialize, Serialize};
use thiserror::Error;
use time::Duration;

use crate::text::{has_control, string_value};

/// A member's role.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// A person who also manages the project: members, tokens, settings, forced releases.
    Admin,
    /// A person working in the project.
    Member,
    /// An integration bot that feeds the project from an outside tracker. It is never a person: it
    /// holds no claim, receives no message and reads no conversation.
    Importer,
}

impl Role {
    /// Whether the role belongs to a person rather than an integration.
    pub const fn is_person(self) -> bool {
        self.person().is_some()
    }

    /// The role as a person has it; `None` for an integration's.
    pub const fn person(self) -> Option<PersonRole> {
        match self {
            Self::Admin => Some(PersonRole::Admin),
            Self::Member => Some(PersonRole::Member),
            Self::Importer => None,
        }
    }

    /// Whether the role may manage the project.
    pub const fn is_admin(self) -> bool {
        matches!(self, Self::Admin)
    }

    /// Whether the role may feed the project's items from an outside tracker: an admin, or the
    /// integration that imports them.
    pub const fn may_import(self) -> bool {
        matches!(self, Self::Admin | Self::Importer)
    }
}

/// The role of a person: what an integration never has, and a person never leaves for another kind of
/// role.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PersonRole {
    /// Also manages the project.
    Admin,
    /// Works in the project.
    Member,
}

impl From<PersonRole> for Role {
    fn from(role: PersonRole) -> Self {
        match role {
            PersonRole::Admin => Self::Admin,
            PersonRole::Member => Self::Member,
        }
    }
}

/// How long after somebody became a member the same request, sent again because its answer was lost,
/// gets them a new token.
pub const SENT_AGAIN_WITHIN: Duration = Duration::minutes(10);

/// Whether a project that has `other_admins` is left with no admin once a member with this role is an
/// admin no more, or no member at all.
pub const fn leaves_no_admin(leaving: Role, other_admins: usize) -> bool {
    leaving.is_admin() && other_admins == 0
}

/// A person's role that becomes another one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RoleChange {
    /// The role until then.
    pub from: PersonRole,
    /// The role since.
    pub to: PersonRole,
}

/// Why a member keeps the role they have.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum RoleRefused {
    /// The member is an integration.
    #[error("an integration is not a person, and its role never changes")]
    Fixed,
    /// The role is not the one that whoever asked had seen.
    #[error("somebody else changed the role meanwhile")]
    ChangedMeanwhile {
        /// The role now.
        now: Role,
    },
    /// Nobody would be left to manage the project.
    #[error("the project would have no admin: make another member an admin first")]
    LastAdmin,
}

/// What giving a member who `is` one role, and was seen as `was`, the role `to` comes to in a project
/// with `other_admins`: the change to make, none when they have that role.
///
/// # Errors
/// [`RoleRefused`] with what is in the way.
pub fn decide_role(
    is: Role,
    was: Role,
    to: PersonRole,
    other_admins: usize,
) -> Result<Option<RoleChange>, RoleRefused> {
    let from = is.person().ok_or(RoleRefused::Fixed)?;
    if from == to {
        return Ok(None);
    }
    if is != was {
        return Err(RoleRefused::ChangedMeanwhile { now: is });
    }
    if leaves_no_admin(is, other_admins) {
        return Err(RoleRefused::LastAdmin);
    }
    Ok(Some(RoleChange { from, to }))
}

/// The name a member is shown by: 1 to 100 characters after trimming, with no control characters.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct DisplayName(String);

/// Why a text is not a display name.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum DisplayNameError {
    /// The trimmed text is empty, longer than 100 characters, or has control characters.
    #[error("a display name is 1 to 100 characters with no control characters")]
    Malformed,
}

impl DisplayName {
    /// Parses a display name, trimming whitespace at both ends.
    ///
    /// # Errors
    /// [`DisplayNameError::Malformed`] when the trimmed text breaks the rules above.
    pub fn parse(value: &str) -> Result<Self, DisplayNameError> {
        let value = value.trim();
        if value.is_empty() || value.chars().count() > 100 || has_control(value) {
            return Err(DisplayNameError::Malformed);
        }
        Ok(Self(value.to_owned()))
    }
}

string_value!(DisplayName, DisplayNameError);

/// A member's login in an outside system (a forge account an integration maps to the member): 1 to
/// 100 characters with no whitespace or control characters.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ExternalLogin(String);

/// Why a text is not an outside login.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ExternalLoginError {
    /// The text is empty, longer than 100 characters, or has whitespace or control characters.
    #[error("an external login is 1 to 100 characters with no spaces or control characters")]
    Malformed,
}

impl ExternalLogin {
    /// Parses an outside login.
    ///
    /// # Errors
    /// [`ExternalLoginError::Malformed`] when the text breaks the rules above.
    pub fn parse(value: &str) -> Result<Self, ExternalLoginError> {
        let ok = !value.is_empty()
            && value.chars().count() <= 100
            && !has_control(value)
            && !value.chars().any(char::is_whitespace);
        if ok {
            Ok(Self(value.to_owned()))
        } else {
            Err(ExternalLoginError::Malformed)
        }
    }

    /// Whether `other` is the same account: forges tell logins apart by their letters, never by
    /// their ASCII case.
    #[must_use]
    pub fn is_same_as(&self, other: &Self) -> bool {
        self.0.eq_ignore_ascii_case(&other.0)
    }
}

string_value!(ExternalLogin, ExternalLoginError);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_admins_and_members_are_people() {
        assert!(Role::Admin.is_person());
        assert!(Role::Member.is_person());
        assert!(!Role::Importer.is_person());
        assert!(Role::Admin.is_admin());
        assert!(!Role::Member.is_admin());
        assert!(!Role::Importer.is_admin());
        assert!(Role::Admin.may_import());
        assert!(Role::Importer.may_import());
        assert!(!Role::Member.may_import());
    }

    #[test]
    fn a_role_changes_only_for_a_person_as_long_as_somebody_manages_the_project() {
        use PersonRole::{Admin, Member};
        use RoleRefused::{ChangedMeanwhile, Fixed, LastAdmin};
        let change = |from, to| Ok(Some(RoleChange { from, to }));
        for (is, to, other_admins, comes_to) in [
            (Role::Member, Admin, 1, change(Member, Admin)),
            (Role::Member, Member, 1, Ok(None)),
            (Role::Admin, Member, 1, change(Admin, Member)),
            (Role::Admin, Member, 0, Err(LastAdmin)),
            (Role::Admin, Admin, 0, Ok(None)),
            (Role::Importer, Admin, 1, Err(Fixed)),
            (Role::Importer, Member, 1, Err(Fixed)),
        ] {
            assert_eq!(
                decide_role(is, is, to, other_admins),
                comes_to,
                "{is:?} to {to:?} beside {other_admins}"
            );
        }
        for (is, was, to, comes_to) in [
            (
                Role::Admin,
                Role::Member,
                Member,
                Err(ChangedMeanwhile { now: Role::Admin }),
            ),
            (Role::Member, Role::Admin, Member, Ok(None)),
        ] {
            assert_eq!(
                decide_role(is, was, to, 1),
                comes_to,
                "{is:?} seen as {was:?}"
            );
        }
    }

    #[test]
    fn display_name_is_trimmed_and_bounded() {
        assert_eq!(DisplayName::parse("  Alice  ").unwrap().as_str(), "Alice");
        assert!(DisplayName::parse(&"a".repeat(100)).is_ok());
        assert_eq!(
            DisplayName::parse(&"a".repeat(101)),
            Err(DisplayNameError::Malformed)
        );
        assert_eq!(DisplayName::parse("   "), Err(DisplayNameError::Malformed));
        assert_eq!(DisplayName::parse("a\nb"), Err(DisplayNameError::Malformed));
    }

    #[test]
    fn external_login_has_no_spaces() {
        assert!(ExternalLogin::parse("alice-gh").is_ok());
        assert_eq!(
            ExternalLogin::parse("alice gh"),
            Err(ExternalLoginError::Malformed)
        );
        assert_eq!(ExternalLogin::parse(""), Err(ExternalLoginError::Malformed));
        assert_eq!(
            ExternalLogin::parse(&"a".repeat(101)),
            Err(ExternalLoginError::Malformed)
        );
        assert_eq!(
            ExternalLogin::parse("a\u{0}"),
            Err(ExternalLoginError::Malformed)
        );
    }

    #[test]
    fn logins_are_the_same_whatever_their_ascii_case() {
        let login = |text: &str| ExternalLogin::parse(text).unwrap();
        for (one, other, same) in [
            ("alice-gh", "alice-gh", true),
            ("Alice-GH", "alice-gh", true),
            ("alice-gh", "alice-g", false),
            ("alice-gh", "bob-gh", false),
        ] {
            assert_eq!(login(one).is_same_as(&login(other)), same, "{one} {other}");
            assert_eq!(login(other).is_same_as(&login(one)), same, "{other} {one}");
        }
    }
}
