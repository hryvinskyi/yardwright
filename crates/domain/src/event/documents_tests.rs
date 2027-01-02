use std::collections::BTreeSet;

use serde_json::json;

use super::*;
use crate::event::{Audience, EventKind};
use crate::member::DisplayName;
use crate::testing::{ALICE, BOB};

fn changed(authors: Vec<DocumentAuthor>, cause: Option<VersionCause>) -> DocumentChanged {
    DocumentChanged {
        document: DocumentId(7),
        path: DocumentPath::parse("Plans/fees.md").unwrap(),
        was: None,
        version: VersionId(12),
        cause,
        authors,
        run: None,
        opened: Vec::new(),
        settled: Vec::new(),
    }
}

#[test]
fn a_change_is_the_doing_of_its_only_author_and_rewritten_links_are_nobodys() {
    let alice = || DocumentAuthor::Member(ALICE);
    let erin = || DocumentAuthor::Name(DisplayName::parse("Erin").unwrap());
    let links = VersionCause::LinksRewritten {
        of: BTreeSet::from([DocumentId(3)]),
    };
    for (authors, cause, done_by, members) in [
        (
            vec![alice()],
            Some(VersionCause::Edited),
            Some(ALICE),
            vec![ALICE],
        ),
        (vec![alice()], None, Some(ALICE), vec![ALICE]),
        (vec![alice()], Some(links), None, vec![ALICE]),
        (vec![erin()], Some(VersionCause::Written), None, vec![]),
        (
            vec![alice(), erin(), DocumentAuthor::Member(BOB)],
            Some(VersionCause::Edited),
            None,
            vec![ALICE, BOB],
        ),
        (vec![], Some(VersionCause::Edited), None, vec![]),
    ] {
        let kind = EventKind::DocumentChanged(changed(authors, cause));
        assert_eq!(kind.done_by(), done_by, "{kind:?}");
        assert_eq!(kind.members(), BTreeSet::from_iter(members), "{kind:?}");
        assert_eq!(kind.audience(), Audience::People);
    }
}

#[test]
fn a_change_is_written_with_its_authors_and_cause_and_without_what_it_has_not() {
    let erin = DocumentAuthor::Name(DisplayName::parse("Erin").unwrap());
    let settled = VersionCause::Settled {
        conflict: ConflictId(4),
    };
    let short = changed(vec![DocumentAuthor::Member(ALICE), erin], Some(settled));
    assert_eq!(
        serde_json::to_value(EventKind::DocumentChanged(short)).unwrap(),
        json!({"kind": "document_changed", "payload": {
            "document": 7,
            "path": "Plans/fees.md",
            "version": 12,
            "cause": {"kind": "settled", "conflict": 4},
            "authors": [{"member": ALICE}, {"name": "Erin"}],
        }})
    );
    for (cause, written) in [
        (VersionCause::Written, json!({"kind": "written"})),
        (VersionCause::Edited, json!({"kind": "edited"})),
        (VersionCause::Live, json!({"kind": "live"})),
        (VersionCause::Moved, json!({"kind": "moved"})),
        (
            VersionCause::LinksRewritten {
                of: BTreeSet::from([DocumentId(3), DocumentId(2)]),
            },
            json!({"kind": "links_rewritten", "of": [2, 3]}),
        ),
        (VersionCause::Removed, json!({"kind": "removed"})),
        (VersionCause::Restored, json!({"kind": "restored"})),
        (
            VersionCause::WentBack { to: VersionId(9) },
            json!({"kind": "went_back", "to": 9}),
        ),
    ] {
        assert_eq!(serde_json::to_value(&cause).unwrap(), written);
    }
}
