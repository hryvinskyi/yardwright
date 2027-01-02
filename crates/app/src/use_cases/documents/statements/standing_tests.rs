use std::collections::BTreeSet;

use super::*;
use crate::use_cases::documents::statements::testing::{
    Code, base, commit, confirm, input, repo, written,
};
use crate::use_cases::documents::testing::Base;

const TEXT: &str = "Rules of `Fees::total`.\n\nRules of `Rates::of`.\n";

async fn known(base: &Base, document: DocumentId) -> Vec<String> {
    let mut tx = base.env.deps.store.read().await.unwrap();
    let known = tx.known_addresses(base.env.project, document).await;
    let known = known.unwrap().into_iter();
    known
        .map(|one| format!("{} {}", one.written, one.path))
        .collect()
}

#[tokio::test]
async fn a_check_comes_into_force_with_its_code_and_stays_so() {
    let base = base().await;
    let id = base.begin("a.md", TEXT).await;
    let code = Code::published("aaaa", &[("Fees::total", 2), ("Rates::of", 2)]);
    let mut checks = Vec::new();
    for paragraph in [0, 1] {
        let mut of_branch = input(&base, id, TEXT, paragraph);
        of_branch.commits = [(repo("api"), commit("bbbb"))].into();
        code.publish("bbbb", &[("Fees::total", 2), ("Rates::of", 2)]);
        let kept = confirm(&base, &code, base.bob(), of_branch).await;
        checks.push(kept.unwrap().check);
    }
    // The same checks as if the branch had other code when they were made.
    let project = base.env.project;
    let mut tx = base.env.deps.store.begin().await.unwrap();
    for check in &mut checks {
        check.id.0 += 1000;
        tx.insert_check(project, check).await.unwrap();
    }
    tx.commit().await.unwrap();
    let put = PutChecksInForce::new(&base.env.deps, code.clone());
    let in_force = async || {
        let mut tx = base.env.deps.store.read().await.unwrap();
        let mut commits = Vec::new();
        for check in &checks {
            let kept = tx.check(project, check.id).await.unwrap().unwrap();
            let since = kept.in_force.map(|since| since.commits);
            commits.push(since.map(|commits| commits[&repo("api")].clone()));
        }
        commits
    };

    code.publish("cccc", &[("Fees::total", 1), ("Rates::of", 1)]);
    assert_eq!(put.execute(project).await.unwrap(), 0);
    assert_eq!(in_force().await, [None, None]);
    code.publish("dddd", &[("Fees::total", 2), ("Rates::of", 1)]);
    assert_eq!(put.execute(project).await.unwrap(), 1);
    assert_eq!(in_force().await, [Some(commit("dddd")), None]);
    code.publish("eeee", &[("Fees::total", 3), ("Rates::of", 1)]);
    assert_eq!(put.execute(project).await.unwrap(), 0);
    assert_eq!(in_force().await, [Some(commit("dddd")), None]);
}

#[tokio::test]
async fn words_that_led_somewhere_are_known_while_the_document_has_them() {
    let base = base().await;
    let id = base.begin("a.md", TEXT).await;
    let project = base.env.project;
    let keep = KeepKnownAddresses::new(&base.env.deps);
    let of = |text: &str, path: &str| KnownAddress {
        document: id,
        written: written(text),
        repo: repo("api"),
        path: path.to_owned(),
        symbol: None,
        commit: commit("aaaa"),
    };
    let found = vec![
        of("Fees::total", "src/fees.rs"),
        of("Rates::of", "src/rates.rs"),
        of("Tax::of", "src/tax.rs"),
    ];
    keep.execute(project, id, found).await.unwrap();
    let both = ["Fees::total src/fees.rs", "Rates::of src/rates.rs"];
    assert_eq!(known(&base, id).await, both);

    let moved = vec![of("Fees::total", "src/charges.rs")];
    keep.execute(project, id, moved).await.unwrap();
    assert_eq!(known(&base, id).await, both);

    let text = "Rules of `Rates::of`.\n";
    base.overwrite(base.alice(), "a.md", id, text).await;
    keep.execute(project, id, Vec::new()).await.unwrap();
    assert_eq!(known(&base, id).await, both[1..]);
}

#[tokio::test]
async fn what_a_note_names_is_known_however_much_that_is() {
    let base = base().await;
    let names: BTreeSet<String> = (0..=ADDRESSES_AT_ONCE)
        .map(|number| format!("Fees::rule_{number}"))
        .collect();
    let text: String = names.iter().map(|name| format!("- `{name}`\n")).collect();
    let id = base.begin("a.md", &text).await;
    let found = names.iter().map(|name| KnownAddress {
        document: id,
        written: written(name),
        repo: repo("api"),
        path: "src/fees.rs".to_owned(),
        symbol: None,
        commit: commit("aaaa"),
    });
    let keep = KeepKnownAddresses::new(&base.env.deps);
    let keep = keep.execute(base.env.project, id, found.collect());
    keep.await.unwrap();
    assert_eq!(known(&base, id).await.len(), names.len());
}
