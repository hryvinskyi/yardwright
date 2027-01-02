//! The caller, their project with its repositories and settings, and the server's versions.

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use yw_domain::colour::Colour;
use yw_domain::handle::Handle;
use yw_domain::hot_rule::HotRuleRegistry;
use yw_domain::project::{ProjectName, ProjectSlug};
use yw_domain::repo::{RemoteUrl, RepoId};
use yw_domain::settings::{ProjectSettings, SettingsDocument, SettingsError};

use crate::api::Member;
use crate::token::Token;

/// The caller's project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectRef {
    /// Its slug.
    pub slug: ProjectSlug,
}

/// A repository a checkout's configuration may name. The one repository of a project that lists
/// none has no remote.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoRef {
    /// Its id.
    pub id: RepoId,
    /// Its normalised remote.
    pub remote: Option<RemoteUrl>,
}

/// `GET /v1/version`: the server's version, the oldest client it serves and the client it
/// recommends, each when set.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Versions {
    /// The server's own version.
    pub server: semver::Version,
    /// The oldest client the server serves.
    #[serde(default)]
    pub min_client: Option<semver::Version>,
    /// The client the server recommends.
    #[serde(default)]
    pub latest_client: Option<semver::Version>,
    /// Whether everything a member makes takes the key of its sending; `false` from a server that does
    /// not say.
    #[serde(default)]
    pub sending_keys: bool,
}

/// `GET /v1/me`: the caller, their project, its repositories and its settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Me {
    /// The caller.
    pub member: Member,
    /// Their project.
    pub project: ProjectRef,
    /// The repositories a checkout may name.
    pub repos: Vec<RepoRef>,
    /// The settings in their normal form.
    pub settings: SettingsDocument,
    /// Whether the server keeps documents for the project.
    #[serde(default)]
    pub keeps_documents: bool,
}

impl Me {
    /// The settings, validated with the hot-file rule kinds this client knows.
    ///
    /// # Errors
    /// [`SettingsError`] when the settings use something this client does not know, such as a
    /// rule kind added to the server after this client was built.
    pub fn project_settings(&self) -> Result<ProjectSettings, SettingsError> {
        ProjectSettings::parse(&self.settings, &HotRuleRegistry::standard())
    }
}

/// `PUT /v1/admin/settings`'s answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettingsApplied {
    /// The settings in force, in their normal form.
    pub settings: SettingsDocument,
    /// Whether they differ from the ones before.
    pub changed: bool,
    /// What in them works otherwise than the admin may expect, one sentence each.
    #[serde(default)]
    pub warnings: Vec<String>,
}

/// How a project looks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Look {
    /// Its name; `None` when it has none, and is called by its slug.
    pub name: Option<ProjectName>,
    /// Its colour.
    pub colour: Colour,
}

/// `PATCH /v1/admin/project`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ChangeLook {
    /// The look it gets.
    #[serde(flatten)]
    pub to: Look,
    /// The look the caller saw it have.
    pub was: Look,
}

/// Why a project takes no changes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectClosed {
    /// It moved to another server.
    Moved {
        /// The address of that server, when the operator gave it.
        to: Option<String>,
    },
    /// It is to be deleted.
    Ends {
        /// When it is erased.
        #[serde(with = "time::serde::rfc3339")]
        at: OffsetDateTime,
        /// The admin who asked for it; `None` for the server's operator.
        by: Option<Handle>,
    },
}

/// `POST /v1/admin/project/keep`'s answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptProject {
    /// Why the project still takes no changes; `None` when it takes them.
    pub closed: Option<ProjectClosed>,
}

/// `POST /v1/projects`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NewProject {
    /// Its slug.
    pub slug: ProjectSlug,
    /// Its name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<ProjectName>,
    /// Its colour; the server chooses when there is none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub colour: Option<Colour>,
    /// The key of its making: `yw_` and 32 to 128 letters, digits, `-` or `_` that nobody can guess.
    pub key: Token,
}

/// A project just made; the caller's token for it is shown in this answer only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MadeProject {
    /// Its slug.
    pub slug: ProjectSlug,
    /// The caller's token for it.
    pub token: Token,
}
