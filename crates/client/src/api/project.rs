//! The caller, their project with its repositories and settings, and the server's versions.

use serde::{Deserialize, Serialize};

use yw_domain::hot_rule::HotRuleRegistry;
use yw_domain::project::ProjectSlug;
use yw_domain::repo::{RemoteUrl, RepoId};
use yw_domain::settings::{ProjectSettings, SettingsDocument, SettingsError};

use crate::api::Member;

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
