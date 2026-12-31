//! What a client older than a feature cannot read is left out of what it is served: the settings
//! of `GET /v1/me` (protected tags, branch patterns, the settings by which the server ends claims,
//! takes areas from them or grants edits in them on its own, the hot rules' recipes, the recipients of
//! what is published, the shared code graph, the knowledge base), the frozen refs of the slots in the
//! answers of `GET /v1/status` and of the slot routes, and what an item's history says of its parent, of its
//! labels, of the links taken back, of the notes changed or deleted, of its files and of the checks of its
//! work.

use std::borrow::Cow;
use std::convert::Infallible;

use axum::extract::FromRequestParts;
use axum::http::header;
use axum::http::request::Parts;
use semver::Version;

use yw_domain::event::EventKind;
use yw_domain::item::ItemField;
use yw_domain::settings::{ListsDocument, ProjectSettings, SettingsDocument};
use yw_domain::slot::BranchPattern;

use super::client_version;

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

/// The first client that reads who reads a repository's published code graph and what is kept of it
/// (`code`). An older one refuses settings that hold it, and then judges nothing.
pub const CODE_SINCE: Version = Version::new(0, 10, 0);

/// The first client that reads what a project says of its knowledge base (`knowledge`). An older one refuses
/// settings that hold it, and then judges nothing.
pub const KNOWLEDGE_SINCE: Version = Version::new(0, 11, 0);

/// The first client that reads the lists of names an item's fields take (`lists`). An older one
/// refuses settings that hold them, and then judges nothing.
pub const LISTS_SINCE: Version = Version::new(0, 3, 0);

/// The first client that reads who decides on what is published to a recipient (`recipients`). An older
/// one refuses settings that name one, and then judges nothing.
pub const RECIPIENTS_SINCE: Version = Version::new(0, 10, 0);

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

/// The first client that reads what a check of an item's work came to: it passes over an event it does
/// not know. An older one cannot read a page of an item's history that holds such an event.
pub const QA_SINCE: Version = Version::new(0, 8, 0);

/// The first client that reads that an item's labels changed: it passes over a field it does not
/// know. An older one cannot read a page of an item's history that holds such a change.
pub const LABELS_SINCE: Version = Version::new(0, 8, 0);

/// What the caller's client can read, from the version its `User-Agent` names (see
/// [`client_version`]): everything for a current client and for any caller that names none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClientReads {
    protected_tags: bool,
    branch_patterns: bool,
    claim_endings: bool,
    recipes: bool,
    code: bool,
    knowledge: bool,
    lists: bool,
    recipients: bool,
    pages: bool,
    subtasks: bool,
    note_changes: bool,
    files: bool,
    qa: bool,
    labels: bool,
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
            code: since(&CODE_SINCE),
            knowledge: since(&KNOWLEDGE_SINCE),
            lists: since(&LISTS_SINCE),
            recipients: since(&RECIPIENTS_SINCE),
            pages: release
                .as_ref()
                .is_some_and(|client| client >= &PAGES_SINCE),
            subtasks: since(&SUBTASKS_SINCE),
            note_changes: since(&NOTE_CHANGES_SINCE),
            files: since(&FILES_SINCE),
            qa: since(&QA_SINCE),
            labels: since(&LABELS_SINCE),
        }
    }

    /// The settings as this client can read them: for a `yw` client older than [`KNOWLEDGE_SINCE`],
    /// without what they say of the knowledge base; older than [`RECIPIENTS_SINCE`], without who decides on
    /// what is published; older than [`CODE_SINCE`], without what they say of the code graphs; older than
    /// [`LISTS_SINCE`], without the lists of names an item's fields take; older than [`RECIPES_SINCE`],
    /// without the hot rules' recipes; older than [`CLAIM_ENDINGS_SINCE`], with the settings by which the
    /// server ends claims, takes areas from them or grants edits in them on its own left at their defaults,
    /// so the document leaves them out; older than [`BRANCH_PATTERNS_SINCE`] also without branch patterns,
    /// protected or frozen, and older than [`PROTECTED_TAGS_SINCE`] also without protected tags; whole for
    /// any other caller.
    pub fn settings(self, settings: &ProjectSettings) -> SettingsDocument {
        let mut readable = Cow::Borrowed(settings);
        if !self.knowledge {
            readable = Cow::Owned(readable.without_knowledge());
        }
        if !self.code {
            readable = Cow::Owned(readable.without_code());
        }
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
        if !self.recipients {
            document.recipients.clear();
        }
        document
    }

    /// Whether a list asked for without a page is answered a page: only to a `yw` client at
    /// [`PAGES_SINCE`] or later, never to a caller that names no client version.
    pub const fn reads_pages(self) -> bool {
        self.pages
    }

    /// The event of an item's history as this client can read it: for a `yw` client older than
    /// [`SUBTASKS_SINCE`], without the change of an item's parent and nothing of a link that was taken
    /// back; older than [`LABELS_SINCE`], without the change of its labels; nothing of an event that
    /// says only what is left out; older than [`NOTE_CHANGES_SINCE`], nothing of a note that was
    /// changed or deleted; older than [`FILES_SINCE`], nothing of a file; older than
    /// [`QA_SINCE`], nothing of what a check came to nor of a claim that passed to a run or back.
    pub fn event(self, kind: EventKind) -> Option<EventKind> {
        match kind {
            EventKind::NoteChanged(_) | EventKind::NoteRemoved(_) if !self.note_changes => None,
            EventKind::FileAttached(_) | EventKind::FileRemoved(_) if !self.files => None,
            EventKind::QaTold(_) | EventKind::ClaimPassed(_) if !self.qa => None,
            EventKind::Unlinked(_) if !self.subtasks => None,
            EventKind::ItemChanged(mut changed) => {
                changed.changes.retain(|change| self.field(change.field));
                (!changed.changes.is_empty()).then_some(EventKind::ItemChanged(changed))
            }
            read @ (EventKind::ItemCreated(_)
            | EventKind::Claimed(_)
            | EventKind::Renewed(_)
            | EventKind::TakenOver(_)
            | EventKind::Released(_)
            | EventKind::Completed(_)
            | EventKind::ItemReopened(_)
            | EventKind::ForceReleased(_)
            | EventKind::ReleasedStale(_)
            | EventKind::AreasReturned(_)
            | EventKind::AreasHandedOn(_)
            | EventKind::Reserved(_)
            | EventKind::Granted(_)
            | EventKind::GrantRevoked(_)
            | EventKind::ThreadStarted(_)
            | EventKind::MessagePosted(_)
            | EventKind::SettingsChanged(_)
            | EventKind::ItemUpdated(_)
            | EventKind::DependencyAdded(_)
            | EventKind::DependencyRemoved(_)
            | EventKind::Acked(_)
            | EventKind::WideClaimed(_)
            | EventKind::WideGrantedByAck(_)
            | EventKind::SlotTaken(_)
            | EventKind::SlotRenewed(_)
            | EventKind::SlotQueued(_)
            | EventKind::SlotLeft(_)
            | EventKind::SlotOffered(_)
            | EventKind::SlotOfferLapsed(_)
            | EventKind::SlotReleased(_)
            | EventKind::SlotExpired(_)
            | EventKind::SlotForceReleased(_)
            | EventKind::SlotStalled(_)
            | EventKind::SlotResumed(_)
            | EventKind::SlotStallTakenOver(_)
            | EventKind::Escalated(_)
            | EventKind::MemberRemoved(_)
            | EventKind::ProjectChanged(_)
            | EventKind::MemberRoleChanged(_)
            | EventKind::MemberJoined(_)
            | EventKind::InvitationMade(_)
            | EventKind::InvitationWithdrawn(_)
            | EventKind::ProjectEnding(_)
            | EventKind::ProjectKept(_)
            | EventKind::Pruned(_)
            | EventKind::ThreadDeleted(_)
            | EventKind::ReviewStarted(_)
            | EventKind::PrMerged(_)
            | EventKind::PrClosed(_)
            | EventKind::PrDropped(_)
            | EventKind::ReviewEnded(_)
            | EventKind::CompletedByMerge(_)
            | EventKind::CompletedByClose(_)
            | EventKind::BranchRecorded(_)
            | EventKind::FootprintChanged(_)
            | EventKind::OverlapFound(_)
            | EventKind::OverlapOrdered(_)
            | EventKind::YieldRequested(_)
            | EventKind::AreaHandedOver(_)
            | EventKind::ClaimNarrowed(_)
            | EventKind::ClaimPassed(_)
            | EventKind::WaitWithdrawn(_)
            | EventKind::YieldUnescalated(_)
            | EventKind::HookReported(_)
            | EventKind::FeedbackGiven(_)
            | EventKind::PrStateReported(_)
            | EventKind::PrHeadChanged(_)
            | EventKind::WorktreeTaken(_)
            | EventKind::WorktreeReleased(_)
            | EventKind::RunMoved(_)
            | EventKind::CandidateMoved(_)
            | EventKind::DocumentChanged(_)
            | EventKind::ItemMoved(_)
            | EventKind::HoldSet(_)
            | EventKind::HoldLifted(_)
            | EventKind::NoteAdded(_)
            | EventKind::NoteChanged(_)
            | EventKind::NoteRemoved(_)
            | EventKind::NoteReacted(_)
            | EventKind::FileAttached(_)
            | EventKind::FileRemoved(_)
            | EventKind::Linked(_)
            | EventKind::Unlinked(_)
            | EventKind::ItemDropped(_)
            | EventKind::StageChanged(_)
            | EventKind::EvidenceGiven(_)
            | EventKind::QaTold(_)
            | EventKind::ItemPublished(_)
            | EventKind::LabelChanged(_)) => Some(read),
        }
    }

    /// Whether this client reads that `field` of an item changed.
    const fn field(self, field: ItemField) -> bool {
        match field {
            ItemField::Parent => self.subtasks,
            ItemField::Labels => self.labels,
            ItemField::Title
            | ItemField::Priority
            | ItemField::Severity
            | ItemField::Module
            | ItemField::Environment
            | ItemField::WorkType
            | ItemField::Summary
            | ItemField::AreasHint => true,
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

#[cfg(test)]
mod tests {
    use yw_domain::event::{
        AuthoredNote, ClaimOwner, ClaimPassed, HandledFile, ItemChanged, QaTold, Unlinked,
    };
    use yw_domain::hot_rule::HotRuleRegistry;
    use yw_domain::ids::{FileId, ItemId, MemberId, NoteId};
    use yw_domain::item::{ChangeReason, FieldChange, FileName, LinkKind, QaResult, QaSummary};
    use yw_domain::run::RunKey;

    use super::*;

    #[test]
    fn a_client_before_subtasks_and_labels_reads_of_an_edit_what_it_knows_and_nothing_of_a_link_taken_back()
     {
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
        let labels = edit(vec![change(ItemField::Labels)]);
        let before = ClientReads::of(Some("yw/0.7.1"));
        for (sent, read) in [
            (&title, Some(&title)),
            (&both, Some(&title)),
            (&parent, None),
            (&labels, None),
            (&taken_back, None),
        ] {
            assert_eq!(before.event(sent.clone()).as_ref(), read, "{sent:?}");
        }
        for reads in [ClientReads::of(Some("yw/0.8.0")), ClientReads::of(None)] {
            for sent in [&both, &labels, &taken_back] {
                assert_eq!(reads.event(sent.clone()).as_ref(), Some(sent));
            }
        }
    }

    #[test]
    fn a_client_before_changed_notes_files_checks_and_passed_claims_reads_nothing_of_them() {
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
            EventKind::QaTold(QaTold {
                item,
                by,
                result: QaResult::Passed,
                commit: None,
                summary: QaSummary::parse("The totals agree").unwrap(),
                needs_person: None,
                hold: None,
                lifted: None,
            }),
            EventKind::ClaimPassed(ClaimPassed {
                item,
                member: by,
                run: RunKey::parse("r-0123456789ab").unwrap(),
                to: ClaimOwner::Run,
            }),
        ] {
            let read = |agent| ClientReads::of(agent).event(event.clone());
            assert_eq!(read(Some("yw/0.7.1")), None, "{event:?}");
            for agent in [Some("yw/0.8.0"), None] {
                assert_eq!(read(agent), Some(event.clone()), "{agent:?}");
            }
        }
    }

    #[test]
    fn a_client_before_the_shared_code_graph_reads_the_settings_without_it() {
        let document: SettingsDocument = serde_json::from_str(
            r#"{"hot":[{"paths":["gen/**"],"kind":"free"}],"code":{"readers":["alice"]}}"#,
        )
        .unwrap();
        let settings =
            ProjectSettings::parse(&document, &yw_domain::hot_rule::HotRuleRegistry::standard())
                .unwrap();
        let read = |agent| ClientReads::of(agent).settings(&settings);
        let older = read(Some("yw/0.9.1"));
        assert_eq!((older.code, older.hot), (None, document.hot));
        for agent in [Some("yw/0.10.0"), Some("curl/8.5.0"), None] {
            assert_eq!(read(agent).code, document.code, "{agent:?}");
        }
    }

    #[test]
    fn a_client_before_the_knowledge_base_reads_the_settings_without_it() {
        let document: SettingsDocument = serde_json::from_str(
            r#"{"hot":[{"paths":["gen/**"],"kind":"free"}],"knowledge":{"enabled":true}}"#,
        )
        .unwrap();
        let settings =
            ProjectSettings::parse(&document, &yw_domain::hot_rule::HotRuleRegistry::standard())
                .unwrap();
        let read = |agent| ClientReads::of(agent).settings(&settings);
        let older = read(Some("yw/0.10.0"));
        assert_eq!((older.knowledge, older.hot), (None, document.hot));
        for agent in [Some("yw/0.11.0"), Some("curl/8.5.0"), None] {
            assert_eq!(read(agent).knowledge, document.knowledge, "{agent:?}");
        }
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
        let settings = ProjectSettings::parse(&document, &HotRuleRegistry::standard()).unwrap();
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
    fn a_client_before_recipients_is_served_the_settings_without_them() {
        let document: SettingsDocument = serde_json::from_str(
            r#"{"arbiters":["bob"],"recipients":[{"name":"production","approvers":["alice"]}]}"#,
        )
        .unwrap();
        let settings = ProjectSettings::parse(&document, &HotRuleRegistry::standard()).unwrap();
        let named = |agent: Option<&str>| {
            let served = ClientReads::of(agent).settings(&settings);
            assert_eq!(served.arbiters, ["bob"], "{agent:?}");
            served.recipients.len()
        };
        assert_eq!(named(Some("yw/0.9.1")), 0);
        assert_eq!(named(Some("yw/0.10.0")), 1);
        assert_eq!(named(None), 1);
    }
}
