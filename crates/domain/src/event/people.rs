//! What happened to a project itself, to the roles of its members, and to the invitations into it.

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::colour::Colour;
use crate::ids::MemberId;
use crate::member::{PersonRole, Role};
use crate::project::ProjectName;

/// A project got another name or another colour.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectChanged {
    /// The name it has since; `None` when it goes by its slug.
    pub name: Option<ProjectName>,
    /// The colour it has since.
    pub colour: Colour,
    /// The admin who changed it; `None` for the service's operator.
    pub by: Option<MemberId>,
}

/// A person got another role.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemberRoleChanged {
    /// The member.
    pub member: MemberId,
    /// The role until then.
    pub from: PersonRole,
    /// The role since.
    pub to: PersonRole,
    /// The admin who changed it; `None` for the service's operator.
    pub by: Option<MemberId>,
}

/// Somebody became a member.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemberJoined {
    /// The member.
    pub member: MemberId,
    /// Their role.
    pub role: Role,
    /// The admin whose invitation they joined with; `None` when they were added without one, or with
    /// one of the service's operator.
    pub invited_by: Option<MemberId>,
}

/// An invitation into the project was made.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InvitationMade {
    /// The role of whoever joins with it.
    pub role: PersonRole,
    /// The admin who made it; `None` for the service's operator.
    pub by: Option<MemberId>,
}

/// An invitation into the project was taken back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InvitationWithdrawn {
    /// The admin who took it back; `None` for the service's operator.
    pub by: Option<MemberId>,
}

/// The project takes no changes any more, and is deleted when its time runs out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectEnding {
    /// When its time runs out.
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    /// The admin who asked for it; `None` for the service's operator.
    pub by: Option<MemberId>,
}

/// The project is not deleted after all, and takes changes again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectKept {
    /// The admin who kept it; `None` for the service's operator.
    pub by: Option<MemberId>,
}
