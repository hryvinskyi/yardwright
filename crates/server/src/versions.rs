//! Which `yw` clients the server serves, and which release it recommends.
//!
//! A client names its version in its `User-Agent` (`yw/<semver>`, or `dibs/<semver>` from a client
//! started under the program's older name, which is judged the same). A request of the API from a
//! client older than the oldest one accepted is answered `426 Upgrade Required`, with one sentence
//! saying how to update under the name the client sent, before anything else reads it. A request
//! that names no such version — a browser, a probe, another tool — is not judged. `/v1/version` is
//! never refused, so a client too old for everything else can still learn what to update to.
//!
//! What a client older than a feature cannot read is left out of what it is served: see
//! [`ClientReads`].

mod reads;

use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use semver::Version;

use yw_domain::program::{self, ProgramVersion};

use crate::error::ApiError;
use crate::incoming::let_go_by;

pub use reads::{
    BRANCH_PATTERNS_SINCE, CLAIM_ENDINGS_SINCE, ClientReads, FILES_SINCE, LISTS_SINCE,
    NOTE_CHANGES_SINCE, PAGES_SINCE, PROTECTED_TAGS_SINCE, RECIPES_SINCE, SUBTASKS_SINCE,
};

/// The release of yw this server is.
pub const RELEASE: &str = env!("CARGO_PKG_VERSION");

/// Where the latest release can be installed from by hand.
pub const INSTALL_URL: &str = "https://github.com/hryvinskyi/yardwright#install";

/// The route that tells clients which versions the server accepts and recommends.
pub const VERSION_ROUTE: &str = "/v1/version";

/// The oldest client version served and the version clients are told to update to, each when set.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClientVersions {
    min: Option<Version>,
    latest: Option<Version>,
}

/// The two versions contradict each other.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the latest client {latest} is older than the oldest client accepted, {min}")]
pub struct VersionsContradict {
    /// The oldest client accepted.
    pub min: Version,
    /// The client recommended.
    pub latest: Version,
}

impl ClientVersions {
    /// The versions, the recommended one never older than the oldest one accepted.
    ///
    /// # Errors
    /// [`VersionsContradict`] when `latest` is older than `min`.
    pub fn new(min: Option<Version>, latest: Option<Version>) -> Result<Self, VersionsContradict> {
        if let (Some(min), Some(latest)) = (&min, &latest)
            && latest < min
        {
            return Err(VersionsContradict {
                min: min.clone(),
                latest: latest.clone(),
            });
        }
        Ok(Self { min, latest })
    }

    /// The oldest client version served, when one is set.
    pub fn min(&self) -> Option<&Version> {
        self.min.as_ref()
    }

    /// The client version clients are told to update to, when one is set.
    pub fn latest(&self) -> Option<&Version> {
        self.latest.as_ref()
    }

    /// The client version one of this `version` is told to update to, when that is a newer one.
    pub fn newer_than(&self, version: &ProgramVersion) -> Option<&Version> {
        let version = Version::parse(version.as_str()).ok()?;
        self.latest().filter(|latest| **latest > version)
    }

    /// The refusal for a request with this `User-Agent`, when it comes from a client older than the
    /// oldest one served.
    pub fn refusal(&self, user_agent: Option<&str>) -> Option<ApiError> {
        let min = self.min.as_ref()?;
        let Client { program, version } = client_version(user_agent?)?;
        if version >= *min {
            return None;
        }
        let target = self.latest.as_ref().unwrap_or(min);
        Some(
            ApiError::new(
                StatusCode::UPGRADE_REQUIRED,
                "client_too_old",
                &format!(
                    "this server serves {program} {min} or newer and this {program} is {version}; update it with {program} self-update, or install {target} or newer from {INSTALL_URL}"
                ),
            )
            .with_detail("min_client", min.to_string()),
        )
    }
}

/// A client of the program, as its `User-Agent` names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Client {
    /// The name of the program the client was started as, the command it answers to.
    pub program: &'static str,
    /// Its version.
    pub version: Version,
}

/// The client a `User-Agent` of the form `<name>/<semver>` names, where `<name>` is one of the
/// program's names, followed by nothing or by a space and more; `None` for any other agent.
pub fn client_version(user_agent: &str) -> Option<Client> {
    let agent = user_agent.trim();
    let (program, rest) = program::NAMES.into_iter().find_map(|name| {
        agent
            .strip_prefix(name)
            .and_then(|rest| rest.strip_prefix('/'))
            .map(|rest| (name, rest))
    })?;
    let version = Version::parse(rest.split_whitespace().next()?).ok()?;
    Some(Client { program, version })
}

/// The version of the client that sent `headers`, when it is a `yw` that names one.
pub fn named_version(headers: &HeaderMap) -> Option<ProgramVersion> {
    let client = client_version(headers.get(header::USER_AGENT)?.to_str().ok()?)?;
    ProgramVersion::parse(&client.version.to_string()).ok()
}

/// Answers an API request from a client older than the oldest one served with the refusal, and
/// passes every other request on.
pub async fn gate(
    State(versions): State<Arc<ClientVersions>>,
    request: Request,
    next: Next,
) -> Response {
    let path = request.uri().path();
    if path.starts_with("/v1/") && path != VERSION_ROUTE {
        let agent = request
            .headers()
            .get(header::USER_AGENT)
            .and_then(|value| value.to_str().ok());
        if let Some(refusal) = versions.refusal(agent) {
            let_go_by(request.into_body()).await;
            return refusal.into_response();
        }
    }
    next.run(request).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(text: &str) -> Version {
        Version::parse(text).unwrap()
    }

    fn versions(min: Option<&str>, latest: Option<&str>) -> ClientVersions {
        ClientVersions::new(min.map(version), latest.map(version)).unwrap()
    }

    #[test]
    fn only_an_agent_under_one_of_the_programs_names_names_a_version() {
        let named = |agent: &str| client_version(agent).map(|client| client.version);
        assert_eq!(named("yw/0.3.1"), Some(version("0.3.1")));
        assert_eq!(named("dibs/0.3.1"), Some(version("0.3.1")));
        assert_eq!(
            named("yw/1.2.0-rc.1 (x86_64-unknown-linux-gnu)"),
            Some(version("1.2.0-rc.1"))
        );
        for other in [
            "curl/8.5.0",
            "yw/",
            "yw/one",
            "Mozilla/5.0 yw/0.3.1",
            "acme-yw/0.3.1",
            "",
        ] {
            assert_eq!(named(other), None, "{other}");
        }
    }

    #[test]
    fn a_client_below_the_oldest_served_is_refused_with_how_to_update_under_its_own_name() {
        let gate = versions(Some("0.4.0"), Some("0.5.2"));
        for name in ["yw", "dibs"] {
            let refusal = gate.refusal(Some(&format!("{name}/0.3.9"))).unwrap();
            assert_eq!(refusal.status(), StatusCode::UPGRADE_REQUIRED);
            assert_eq!(refusal.code(), "client_too_old");
            let message = refusal.message();
            assert!(message.contains("0.4.0 or newer"), "{message}");
            assert!(
                message.contains(&format!("this {name} is 0.3.9")),
                "{message}"
            );
            assert!(
                message.contains(&format!("update it with {name} self-update")),
                "{message}"
            );
            assert!(message.contains("install 0.5.2 or newer"), "{message}");
            assert!(message.ends_with('.'), "{message}");
        }
        assert!(
            versions(Some("0.4.0"), None)
                .refusal(Some("yw/0.4.0-rc.1"))
                .is_some(),
            "a pre-release of the oldest version served is older than it"
        );
    }

    #[test]
    fn a_client_at_or_above_the_oldest_served_or_no_yw_at_all_passes() {
        let gate = versions(Some("0.4.0"), None);
        for agent in [Some("yw/0.4.0"), Some("yw/1.0.0"), Some("curl/8.5.0"), None] {
            assert!(gate.refusal(agent).is_none(), "{agent:?}");
        }
        assert!(
            ClientVersions::default()
                .refusal(Some("yw/0.0.1"))
                .is_none(),
            "without a minimum every client is served"
        );
    }

    #[test]
    fn only_a_version_older_than_the_latest_is_told_to_update() {
        let told = |versions: &ClientVersions, version: &str| {
            let version = ProgramVersion::parse(version).unwrap();
            versions.newer_than(&version).map(ToString::to_string)
        };
        let gate = versions(None, Some("0.10.0"));
        for (version, newer) in [
            ("0.9.1", Some("0.10.0")),
            ("0.10.0-rc.1", Some("0.10.0")),
            ("0.10.0", None),
            ("0.11.0", None),
            ("9", None),
        ] {
            assert_eq!(told(&gate, version).as_deref(), newer, "{version}");
        }
        assert_eq!(told(&versions(Some("0.4.0"), None), "0.9.1"), None);
    }

    #[test]
    fn the_latest_client_is_never_older_than_the_oldest_served() {
        let error =
            ClientVersions::new(Some(version("0.4.0")), Some(version("0.3.0"))).unwrap_err();
        assert!(error.to_string().contains("0.3.0"), "{error}");
        assert!(ClientVersions::new(Some(version("0.4.0")), Some(version("0.4.0"))).is_ok());
    }
}
