//! Which `yw` clients the server serves, and which release it recommends.
//!
//! A client names its version in its `User-Agent` (`yw/<semver>`, or `dibs/<semver>` from a client
//! started under the program's older name, which is judged the same). A request of the API from a
//! client older than the oldest one accepted is answered `426 Upgrade Required`, with one sentence
//! saying how to update under the name the client sent, before anything else reads it. A request
//! that names no such version — a browser, a probe, another tool — is not judged. `/v1/version` is
//! never refused, so a client too old for everything else can still learn what to update to.
//!
//! What a client older than a feature cannot read is left out of what it is served: the settings
//! of `GET /v1/me` (protected tags, branch patterns, the settings by which the server ends claims,
//! takes areas from them or grants edits in them on its own, the hot rules' recipes), the
//! frozen refs of the slots in the answers of `GET /v1/status` and of the slot routes, and what an
//! item's history says of its parent, of the links taken back, of the notes changed or deleted and
//! of its files.

use std::borrow::Cow;
use std::convert::Infallible;
use std::sync::Arc;

use axum::extract::{FromRequestParts, Request, State};
use axum::http::request::Parts;
use axum::http::{StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use semver::Version;

use yw_domain::event::EventKind;
use yw_domain::item::ItemField;
use yw_domain::program;
use yw_domain::settings::{ListsDocument, ProjectSettings, SettingsDocument};
use yw_domain::slot::BranchPattern;

use crate::error::ApiError;
use crate::routes::files::let_go_by;

/// Where the latest release can be installed from by hand.
pub const INSTALL_URL: &str = "https://github.com/hryvinskyi/yardwright#install";

/// The route that tells clients which versions the server accepts and recommends.
pub const VERSION_ROUTE: &str = "/v1/version";

/// The first client that reads protected tags in the settings. An older one refuses settings that
/// hold one, and then judges nothing.
pub const PROTECTED_TAGS_SINCE: Version = Version::new(0, 1, 1);

/// The first client that reads branch patterns (`refs/heads/<prefix>*`), in protected refs and in
/// a slot's frozen refs. An older one refuses settings and slots that hold one.
pub const BRANCH_PATTERNS_SINCE: Version = Version::new(0, 1, 2);

/// The first client that reads the settings by which the server ends claims, takes areas from
/// them, or grants edits in them on a holder's behalf on its own (`release_after`,
/// `idle_area_after`, `free_areas_at`, `grant_after`). An older one refuses settings that hold
/// such a field, and then judges nothing.
pub const CLAIM_ENDINGS_SINCE: Version = Version::new(0, 1, 11);

/// The first client that reads a hot rule's recipe (`recipe`), the command that regenerates the
/// files of a `regenerate` rule. An older one refuses settings that hold one, and then judges
/// nothing.
pub const RECIPES_SINCE: Version = Version::new(0, 1, 11);

/// The first client that reads the lists of names an item's fields take (`lists`). An older one
/// refuses settings that hold them, and then judges nothing.
pub const LISTS_SINCE: Version = Version::new(0, 3, 0);

/// The first client that reads lists page by page (`next`, `shrunk`). A request of a list that
/// asks for no page (no `limit`, no `cursor`) from any other caller — an older client, or one that
/// names no client version — is answered the whole list, in the shape it had before pages.
pub const PAGES_SINCE: Version = Version::new(0, 3, 0);

/// The first client that reads that an item's parent changed and that a link was taken back. An
/// older one cannot read a page of an item's history that holds either.
pub const SUBTASKS_SINCE: Version = Version::new(0, 8, 0);

/// The first client that reads that a note was changed or deleted. An older one cannot read a page of
/// an item's history that holds either.
pub const NOTE_CHANGES_SINCE: Version = Version::new(0, 8, 0);

/// The first client that reads that a file was attached or removed. An older one cannot read a page
/// of an item's history that holds either.
pub const FILES_SINCE: Version = Version::new(0, 8, 0);

/// What the caller's client can read, from the version its `User-Agent` names (see
/// [`client_version`]): everything for a current client and for any caller that names none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClientReads {
    protected_tags: bool,
    branch_patterns: bool,
    claim_endings: bool,
    recipes: bool,
    lists: bool,
    pages: bool,
    subtasks: bool,
    note_changes: bool,
    files: bool,
}

impl ClientReads {
    /// What a client whose `User-Agent` is `user_agent` reads: a pre-release reads what its release
    /// does (`0.1.2-rc.1` as `0.1.2`).
    pub fn of(user_agent: Option<&str>) -> Self {
        let release = user_agent.and_then(client_version).map(|client| {
            Version::new(
                client.version.major,
                client.version.minor,
                client.version.patch,
            )
        });
        let since = |first: &Version| release.as_ref().is_none_or(|client| client >= first);
        Self {
            protected_tags: since(&PROTECTED_TAGS_SINCE),
            branch_patterns: since(&BRANCH_PATTERNS_SINCE),
            claim_endings: since(&CLAIM_ENDINGS_SINCE),
            recipes: since(&RECIPES_SINCE),
            lists: since(&LISTS_SINCE),
            pages: release
                .as_ref()
                .is_some_and(|client| client >= &PAGES_SINCE),
            subtasks: since(&SUBTASKS_SINCE),
            note_changes: since(&NOTE_CHANGES_SINCE),
            files: since(&FILES_SINCE),
        }
    }

    /// The settings as this client can read them: for a `yw` client older than [`LISTS_SINCE`],
    /// without the lists of names an item's fields take; older than [`RECIPES_SINCE`], without the hot rules' recipes; older than [`CLAIM_ENDINGS_SINCE`], with
    /// the settings by which the server ends claims, takes areas from them or grants edits in them
    /// on its own left at their defaults, so the document leaves them out; older than
    /// [`BRANCH_PATTERNS_SINCE`] also without branch patterns, protected or frozen, and older than
    /// [`PROTECTED_TAGS_SINCE`] also without protected tags; whole for any other caller.
    pub fn settings(self, settings: &ProjectSettings) -> SettingsDocument {
        let mut readable = Cow::Borrowed(settings);
        if !self.recipes {
            readable = Cow::Owned(readable.without_recipes());
        }
        if !self.claim_endings {
            readable = Cow::Owned(readable.without_claim_endings());
        }
        if !self.branch_patterns {
            readable = Cow::Owned(readable.without_branch_patterns());
        }
        if !self.protected_tags {
            readable = Cow::Owned(readable.without_protected_tags());
        }
        let mut document = readable.to_document();
        if !self.lists {
            document.lists = ListsDocument::default();
        }
        document
    }

    /// Whether a list asked for without a page is answered a page: only to a `yw` client at
    /// [`PAGES_SINCE`] or later, never to a caller that names no client version.
    pub const fn reads_pages(self) -> bool {
        self.pages
    }

    /// The event of an item's history as this client can read it: for a `yw` client older than
    /// [`SUBTASKS_SINCE`], without the change of an item's parent, and nothing of an event that
    /// says only that or that a link was taken back; older than [`NOTE_CHANGES_SINCE`], nothing of a
    /// note that was changed or deleted; older than [`FILES_SINCE`], nothing of a file.
    pub fn event(self, kind: EventKind) -> Option<EventKind> {
        match kind {
            EventKind::NoteChanged(_) | EventKind::NoteRemoved(_) if !self.note_changes => None,
            EventKind::FileAttached(_) | EventKind::FileRemoved(_) if !self.files => None,
            EventKind::Unlinked(_) if !self.subtasks => None,
            EventKind::ItemChanged(mut changed) if !self.subtasks => {
                changed
                    .changes
                    .retain(|change| change.field != ItemField::Parent);
                (!changed.changes.is_empty()).then_some(EventKind::ItemChanged(changed))
            }
            read => Some(read),
        }
    }

    /// A slot's frozen refs as this client can read them: the branch patterns left out when it
    /// cannot read them.
    pub fn freezes(self, freezes: Vec<BranchPattern>) -> Vec<BranchPattern> {
        if self.branch_patterns {
            return freezes;
        }
        freezes
            .into_iter()
            .filter(|frozen| frozen.prefix().is_none())
            .collect()
    }
}

impl<S: Send + Sync> FromRequestParts<S> for ClientReads {
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Infallible> {
        let agent = parts
            .headers
            .get(header::USER_AGENT)
            .and_then(|value| value.to_str().ok());
        Ok(Self::of(agent))
    }
}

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
    use yw_domain::event::{AuthoredNote, HandledFile, ItemChanged, Unlinked};
    use yw_domain::ids::{FileId, ItemId, MemberId, NoteId};
    use yw_domain::item::{ChangeReason, FieldChange, FileName, LinkKind};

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
    fn a_client_before_subtasks_reads_of_an_edit_what_it_knows_and_nothing_of_a_link_taken_back() {
        let change = |field: ItemField| FieldChange {
            field,
            before: None,
            after: Some("#40".to_owned()),
        };
        let edit = |changes: Vec<FieldChange>| {
            EventKind::ItemChanged(ItemChanged {
                item: ItemId(42),
                by: MemberId(2),
                reason: ChangeReason::parse("split up").unwrap(),
                changes,
            })
        };
        let taken_back = EventKind::Unlinked(Unlinked {
            from: ItemId(42),
            to: ItemId(40),
            kind: LinkKind::Sibling,
            by: MemberId(2),
            reason: ChangeReason::parse("a slip").unwrap(),
        });
        let title = edit(vec![change(ItemField::Title)]);
        let both = edit(vec![change(ItemField::Title), change(ItemField::Parent)]);
        let parent = edit(vec![change(ItemField::Parent)]);
        let before = ClientReads::of(Some("yw/0.7.1"));
        for (sent, read) in [
            (&title, Some(&title)),
            (&both, Some(&title)),
            (&parent, None),
            (&taken_back, None),
        ] {
            assert_eq!(before.event(sent.clone()).as_ref(), read, "{sent:?}");
        }
        for reads in [ClientReads::of(Some("yw/0.8.0")), ClientReads::of(None)] {
            assert_eq!(reads.event(both.clone()), Some(both.clone()));
            assert_eq!(reads.event(taken_back.clone()), Some(taken_back.clone()));
        }
    }

    #[test]
    fn a_client_before_changed_notes_and_files_reads_nothing_of_either() {
        let (item, note, by) = (ItemId(42), NoteId(7), MemberId(2));
        let handled = HandledFile {
            item,
            file: FileId(21),
            by,
            name: FileName::parse("totals.png").unwrap(),
        };
        for event in [
            EventKind::NoteChanged(AuthoredNote { item, note, by }),
            EventKind::NoteRemoved(AuthoredNote { item, note, by }),
            EventKind::FileAttached(handled.clone()),
            EventKind::FileRemoved(handled),
        ] {
            let read = |agent| ClientReads::of(agent).event(event.clone());
            assert_eq!(read(Some("yw/0.7.1")), None, "{event:?}");
            for agent in [Some("yw/0.8.0"), None] {
                assert_eq!(read(agent), Some(event.clone()), "{agent:?}");
            }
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
    fn a_client_reads_what_its_release_reads_and_any_other_caller_everything() {
        let reads = |agent: Option<&str>| {
            let reads = ClientReads::of(agent);
            (
                reads.protected_tags,
                reads.branch_patterns,
                reads.claim_endings,
                reads.recipes,
            )
        };
        assert_eq!(reads(Some("yw/0.1.0")), (false, false, false, false));
        assert_eq!(reads(Some("yw/0.1.1")), (true, false, false, false));
        assert_eq!(reads(Some("yw/0.1.1-rc.3")), (true, false, false, false));
        assert_eq!(reads(Some("yw/0.1.2-rc.1")), (true, true, false, false));
        assert_eq!(reads(Some("yw/0.1.10")), (true, true, false, false));
        assert_eq!(reads(Some("dibs/0.1.10")), (true, true, false, false));
        assert_eq!(reads(Some("yw/0.1.11-rc.1")), (true, true, true, true));
        for agent in [
            Some("yw/0.1.11"),
            Some("yw/0.2.0 (aarch64-apple-darwin)"),
            Some("curl/8.5.0"),
            Some("yw/"),
            None,
        ] {
            assert_eq!(reads(agent), (true, true, true, true), "{agent:?}");
        }

        let document: SettingsDocument = serde_json::from_str(
            r#"{"stale_after":"1d","release_after":"3d","idle_area_after":"2d",
                "free_areas_at":["Ready for QA"],"grant_after":"20m",
                "hot":[{"paths":["**/*.lock"],"kind":"regenerate","recipe":"make lock"}]}"#,
        )
        .unwrap();
        let settings =
            ProjectSettings::parse(&document, &yw_domain::hot_rule::HotRuleRegistry::standard())
                .unwrap();
        let endings = |agent: Option<&str>| {
            let document = ClientReads::of(agent).settings(&settings);
            (
                document.release_after,
                document.idle_area_after,
                document.free_areas_at,
                document.grant_after,
                document.hot.first().and_then(|rule| rule.recipe.clone()),
            )
        };
        assert_eq!(
            endings(Some("yw/0.1.10")),
            (None, None, Vec::new(), None, None),
            "a client older than the claim endings and the recipes is served the settings without them"
        );
        for agent in [
            Some("yw/0.1.11"),
            Some("yw/0.1.11-rc.1"),
            Some("curl/8.5.0"),
            None,
        ] {
            assert_eq!(
                endings(agent),
                (
                    Some("3d".to_owned()),
                    Some("2d".to_owned()),
                    vec!["Ready for QA".to_owned()],
                    Some("20m".to_owned()),
                    Some("make lock".to_owned())
                ),
                "{agent:?}"
            );
        }
    }

    #[test]
    fn the_latest_client_is_never_older_than_the_oldest_served() {
        let error =
            ClientVersions::new(Some(version("0.4.0")), Some(version("0.3.0"))).unwrap_err();
        assert!(error.to_string().contains("0.3.0"), "{error}");
        assert!(ClientVersions::new(Some(version("0.4.0")), Some(version("0.4.0"))).is_ok());
    }
}
