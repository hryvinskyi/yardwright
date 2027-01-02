use yw_domain::run::RunState;
use yw_domain::statement::CheckWords;

use super::*;
use crate::use_cases::documents::statements::testing::{
    Code, base, commit, confirm, input, repo, written,
};
use crate::use_cases::documents::testing::{at, refusal};
use crate::use_cases::testing::runs;

const TEXT: &str = "Rules of `Fees::total`.\n\nThe page calls `web::total`.\n";

fn refused(result: Result<KeptCheck, AppError>) -> StatementRefused {
    match result {
        Err(AppError::Statement(refused)) => *refused,
        other => panic!("not a refusal of a check: {other:?}"),
    }
}

fn written_of(kept: &KeptCheck) -> Vec<&str> {
    let addresses = kept.check.addresses.iter();
    addresses.map(|one| one.written.as_str()).collect()
}

#[tokio::test]
async fn a_check_is_kept_once_with_who_made_it_and_what_it_rests_on() {
    let base = base().await;
    let id = base.begin("a.md", TEXT).await;
    let code = Code::published("aaaa", &[("Fees::total", 1)]);
    let item = base.env.item("gh:acme/widgets#7").await;
    let run = "r-0123456789ab";
    runs(&base.env, &base.env.bob, run, item, RunState::Implementing).await;
    let first = ConfirmStatementInput {
        said: Some(CheckWords::parse("Read it.").unwrap()),
        run: Some(RunKey::parse(run).unwrap()),
        ..input(&base, id, TEXT, 0)
    };

    let made = confirm(&base, &code, base.bob(), first.clone()).await;

    let made = made.unwrap();
    assert_eq!(written_of(&made), ["Fees::total"]);
    assert_eq!(made.check.addresses[0].commit, commit("aaaa"));
    assert_eq!(made.check.by, base.bob().member);
    assert_eq!(made.check.run, first.run);
    assert_eq!(made.check.said, first.said);
    assert_eq!(made.check.version, base.document(id).await.head);
    code.publish("bbbb", &[("Fees::total", 2)]);
    let again = confirm(&base, &code, base.bob(), first.clone()).await;
    assert_eq!(again.unwrap(), made);
    let mut tx = base.env.deps.store.read().await.unwrap();
    let all = tx.checks(base.env.project, CheckFilter::default(), None, 9);
    assert_eq!(all.await.unwrap(), [made]);

    let other = ConfirmStatementInput {
        said: None,
        ..first.clone()
    };
    let taken = confirm(&base, &code, base.bob(), other).await;
    assert_eq!(refusal(taken), DocumentRefused::KeyTaken);
    let by_importer = confirm(&base, &code, &base.env.importer, first).await;
    assert!(matches!(by_importer, Err(AppError::Forbidden)));
}

#[tokio::test]
async fn a_check_is_in_force_when_the_default_branch_has_its_code() {
    let base = base().await;
    let id = base.begin("a.md", TEXT).await;
    let asked = |commit_of_api: &str| ConfirmStatementInput {
        commits: [(repo("api"), commit(commit_of_api))].into(),
        ..input(&base, id, TEXT, 0)
    };
    for (what, now, asked, expected) in [
        ("of its commit", 1, asked("aaaa"), true),
        // Whether the graph can read the code of its own commit is not asked.
        ("unread in its commit", 0, asked("aaaa"), true),
        ("the same code in another commit", 1, asked("bbbb"), true),
        ("unread in another commit", 0, asked("bbbb"), false),
    ] {
        let code = Code::published("aaaa", &[("Fees::total", now)]);
        let kept = confirm(&base, &code, base.bob(), asked).await.unwrap();
        let commits = kept.in_force.map(|since| since.commits);
        let of_api = [(repo("api"), commit("aaaa"))].into();
        assert_eq!(commits, expected.then_some(of_api), "{what}");
    }
}

#[tokio::test]
async fn a_statement_about_code_that_the_member_does_not_read_is_checked_by_another() {
    let base = base().await;
    let id = base.begin("a.md", TEXT).await;
    let code = Code::published("aaaa", &[("web::total", 1)]);
    let by = |who| confirm(&base, &code, who, input(&base, id, TEXT, 1));
    let address = written("web::total");
    let closed = StatementRefused::RepositoryClosed { address };
    assert_eq!(refused(by(base.bob()).await), closed);
    assert_eq!(written_of(&by(base.alice()).await.unwrap()), ["web::total"]);
}

#[tokio::test]
async fn a_check_is_of_what_the_document_says_when_it_is_kept() {
    let base = base().await;
    let id = base.begin("a.md", TEXT).await;
    let code = Code::published("aaaa", &[("Fees::total", 1)]);
    let meddled = base.meddled("a.md", 1);
    let confirmed = ConfirmStatement::new(&meddled, code.clone());
    let asked = input(&base, id, TEXT, 0);
    let kept = confirmed.execute(base.bob(), asked.clone()).await.unwrap();
    assert_eq!(kept.check.version, base.document(id).await.head);

    let other = "Rules of `Fees::sum`.\n";
    base.overwrite(base.alice(), "a.md", id, other).await;
    let asked = ConfirmStatementInput {
        document: at("a.md"),
        key: base.new_key(),
        ..asked
    };
    let StatementRefused::ParagraphUnknown { there } =
        refused(confirm(&base, &code, base.bob(), asked).await)
    else {
        panic!("the paragraph is not there any more");
    };
    assert_eq!(there.paragraphs[0].text.trim(), other.trim());
}
