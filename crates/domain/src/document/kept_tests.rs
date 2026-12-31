use time::OffsetDateTime;

use super::*;
use crate::document::{Leads, LinkForm, Target};
use crate::testing::ALICE;

#[test]
fn a_former_path_leads_to_a_removed_document_only_while_links_are_rewritten() {
    let path = |text: &str| DocumentPath::parse(text).unwrap();
    let from = path("Index.md");
    for (is_removed, is_rewriting, by_old_path, by_last_path, is_free) in [
        (false, true, true, true, false),
        (false, false, true, true, false),
        (true, true, true, true, false),
        (true, false, false, false, true),
    ] {
        let document = Document {
            id: DocumentId(7),
            path: path("Decisions/Fees.md"),
            head: VersionId(20),
            removed_at: is_removed.then_some(OffsetDateTime::UNIX_EPOCH),
        };
        let former = FormerPath {
            document: document.id,
            path: path("Charges.md"),
            moved_by: ALICE,
            through: VersionId(20),
            is_rewriting,
        };
        let directory = Directory::of(std::slice::from_ref(&document), &[former]);
        let is_led = |text| {
            let form = LinkForm::Wiki;
            directory.leads(Target { text, form }, &from) == Leads::To(document.id)
        };
        let what = format!("removed: {is_removed}, rewriting: {is_rewriting}");
        assert_eq!(is_led("Charges"), by_old_path, "{what}");
        assert_eq!(is_led("Fees"), by_last_path, "{what}");
        let admitted = directory.admits(&document.path, None);
        assert_eq!(admitted.is_ok(), is_free, "{what}: {admitted:?}");
    }
}
