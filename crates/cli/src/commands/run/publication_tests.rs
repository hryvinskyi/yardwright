//! What becomes of a publication that is refused here, and of what stood in the pull request before it.

use yw_client::private_file::Principal;
use yw_domain::commit::CommitSha;

use super::*;
use crate::commands::run::journal::record::CiOutcome;
use crate::commands::run::sample::{begun_in_a_pull, published, with_settings};
use crate::commands::run::work::handoff::label_pending;

/// A push whose answer is not known may have landed, and only the remote can say so.
#[test]
fn a_publication_ends_only_with_what_is_wrong_before_anything_is_sent() {
    let sha = CommitSha::parse(&"1".repeat(40)).unwrap();
    for (error, ends) in [
        (TreeError::WouldRewrite(sha), true),
        (TreeError::RemoteOutOfTime, false),
    ] {
        let error = PublishError::Tree(error);
        assert_eq!(is_refused_before_it_is_sent(&error), ends, "{error:?}");
    }
}

#[test]
fn the_first_work_shown_in_a_pull_request_leaves_the_text_and_the_label_that_it_had() {
    let mut on_top_of_others = published(CiOutcome::Accepted, false);
    on_top_of_others.goes_on_from(CommitSha::parse(&"c".repeat(40)).unwrap());
    for (before, is_the_runs) in [
        (published(CiOutcome::Accepted, false), true),
        (on_top_of_others, true),
        (begun_in_a_pull(), false),
    ] {
        let before = with_settings(before, "[run.labels]\npr = 'made-by-a-run'\n");
        let dir = tempfile::tempdir().unwrap();
        let run = before.progress.run.key().clone();
        let journal = Journal::of(dir.path(), &run, Principal::from_env(&|_| None));
        let mut record = before;
        record.standing = record.publication.clone();
        let attempt = record.publication.as_mut().unwrap();
        attempt.phase = PublicationPhase::Push;
        let pull = PrRef::parse("acme/widgets#7").unwrap();
        found(&journal, &mut record, pull.clone(), false).unwrap();
        assert_eq!(label_pending(&record), is_the_runs);
        let phase = record.publication.unwrap().phase;
        let created = is_the_runs;
        assert_eq!(phase, PublicationPhase::Found { pull, created });
        assert_eq!(!record.text_of.is_empty(), is_the_runs);
    }
}
