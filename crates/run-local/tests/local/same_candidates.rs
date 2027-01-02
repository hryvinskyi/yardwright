//! Whether changes that were checked together still go out as they were, with real git and a list that a
//! command prints.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::sync::atomic::AtomicBool;

use serde_json::{Value, json};

use yw_candidate::{Candidate, CandidateId, Change, ChangeName, Need, Needed, Revision, Sameness};
use yw_domain::commit::CommitSha;
use yw_run_local::{
    ChangesCommand, CheckedCandidate, Environment, ReleaseFile, ReleaseScenario, SaidNow,
    still_same,
};

use crate::assembled_commits::{bench, change, commit};
use crate::trees::{Bench, git};

const NOWHERE: &str = "0123456789abcdef0123456789abcdef01234567";

fn name(text: &str) -> ChangeName {
    ChangeName::parse(text).unwrap()
}

fn revision(commit: &CommitSha) -> Revision {
    Revision::parse(commit.as_str()).unwrap()
}

/// What the file of the project says when `base` is its line for the base.
fn scenario(base: &str) -> ReleaseScenario {
    said(base, "production", "make test")
}

fn said(base: &str, recipient: &str, command: &str) -> ReleaseScenario {
    let file = format!(
        "[[candidates]]\nname = \"release\"\n{base}\nrecipient = \"{recipient}\"\n\
         [[candidates.checks]]\nname = \"tests\"\ncommand = \"{command}\"\n"
    );
    let file = ReleaseFile::parse(&file).unwrap();
    file.named("release").unwrap().clone()
}

/// An entry of the list.
fn listed(id: &str, at: &str, needs: &[&str]) -> Value {
    json!({ "id": id, "revision": at, "needs": needs })
}

/// `#1` and `#2`, checked together on the `main` of a remote.
struct Lab {
    bench: Bench,
    base: Revision,
    changes: Vec<(ChangeName, Revision)>,
    id: CandidateId,
}

impl Lab {
    fn new() -> Self {
        let bench = bench();
        let one = change(&bench, "one", "main", "one.txt", "one\n");
        let two = change(&bench, "two", "main", "two.txt", "two\n");
        let base = revision(&commit(&bench.remote, "main"));
        let changes = vec![(name("#1"), revision(&one)), (name("#2"), revision(&two))];
        let order: Vec<Change> = changes
            .iter()
            .map(|(name, revision)| Change {
                name: name.clone(),
                revision: revision.clone(),
                needs: Vec::new(),
                is_in_base: false,
            })
            .collect();
        let checked_by = scenario("base = \"main\"").checked_by;
        let candidate = Candidate::new(base.clone(), &order, checked_by, "production".to_owned());
        let id = candidate.id().unwrap();
        Self {
            bench,
            base,
            changes,
            id,
        }
    }

    /// The commit of `#1` or `#2`.
    fn at(&self, name: &str) -> &str {
        let found = self.changes.iter().find(|(one, _)| one.as_str() == name);
        found.unwrap().1.as_str()
    }

    /// The list as it was when they were checked.
    fn list(&self) -> Vec<Value> {
        vec![
            listed("#1", self.at("#1"), &[]),
            listed("#2", self.at("#2"), &[]),
        ]
    }

    /// The list as it was, and `more`.
    fn list_with(&self, more: impl IntoIterator<Item = Value>) -> Vec<Value> {
        self.list().into_iter().chain(more).collect()
    }

    /// What comes of it when `scenario` and `list` are what the project says now, the item of `#1` waits for
    /// `waits_for`, and the changes make `whole` together.
    fn compared(
        &self,
        scenario: &ReleaseScenario,
        list: &[Value],
        waits_for: Option<&str>,
        whole: &str,
    ) -> Sameness {
        let file = self.bench.dir.path().join("list.json");
        fs::write(&file, json!({ "changes": list }).to_string()).unwrap();
        let command = ChangesCommand {
            command: format!("cat '{}'", file.display()),
            variables: Vec::new(),
        };
        let own = |name: &str| std::env::var_os(name).or_else(|| Some(OsString::new()));
        let listing = command.list(
            &self.bench.checkout,
            &Environment::new(&own, &[]),
            &AtomicBool::new(false),
        );
        let needs = waits_for.map(|what| Need {
            of: Needed::Outside(what.to_owned()),
            known_from: "item 7 waits for item 9".to_owned(),
        });
        let checked = CheckedCandidate {
            id: &self.id,
            base: &self.base,
            changes: &self.changes,
            recipient: "production",
            commit: &Revision::parse(whole).unwrap(),
        };
        let now = SaidNow {
            scenario,
            listing: &listing.unwrap(),
            needs: &BTreeMap::from([(name("#1"), needs.into_iter().collect())]),
        };
        still_same(&self.bench.trees, &checked, &now)
    }
}

#[test]
fn what_other_changes_do_to_the_list_does_not_make_a_checked_candidate_another_one() {
    let lab = Lab::new();
    let remote = &lab.bench.remote;
    git(remote, &["update-ref", "refs/tags/v1", "main~1"]);
    git(remote, &["update-ref", "refs/tags/v2", "main"]);
    let older = change(&lab.bench, "older", "main~1", "older.txt", "older\n");
    git(&lab.bench.checkout, &["fetch", "-q", "--tags"]);
    let (one, two, base) = (lab.at("#1"), lab.at("#2"), lab.base.as_str());
    let by_branch = scenario("base = \"origin/main\"");
    for (what, scenario, list) in [
        ("nothing is new", &by_branch, lab.list()),
        (
            "the list has another order",
            &by_branch,
            vec![listed("#2", two, &[]), listed("#1", one, &[])],
        ),
        (
            "a new change names no commit, and two need each other",
            &by_branch,
            lab.list_with([
                json!({ "id": "#7" }),
                listed("#8", NOWHERE, &["#9"]),
                listed("#9", NOWHERE, &["#8"]),
            ]),
        ),
        (
            "a new change was begun before the last release",
            &scenario("base_tag = \"v*\""),
            lab.list_with([listed("#7", older.as_str(), &[])]),
        ),
        (
            "one needs a change that the base holds",
            &by_branch,
            vec![
                listed("#1", one, &["#7"]),
                listed("#2", two, &[]),
                listed("#7", base, &[]),
            ],
        ),
    ] {
        let compared = lab.compared(scenario, &list, None, one);
        assert_eq!(compared, Sameness::Same, "{what}");
    }
}

#[test]
fn a_candidate_that_would_be_another_one_now_is_told_with_what_changed() {
    let lab = Lab::new();
    let (one, two) = (lab.at("#1"), lab.at("#2"));
    let new = change(&lab.bench, "new", "main", "new.txt", "new\n");
    let new = new.as_str();
    let as_before = scenario("base = \"origin/main\"");
    let with_first = |first: Value| vec![first, listed("#2", two, &[])];
    let short = |commit: &str| commit[..12].to_owned();
    for (scenario, list, waits_for, whole, told) in [
        (
            &said("base = \"origin/main\"", "staging", "make test"),
            lab.list(),
            None,
            one,
            "goes to staging now".to_owned(),
        ),
        (
            &said("base = \"origin/main\"", "production", "make lint"),
            lab.list(),
            None,
            one,
            "the commands that check it".to_owned(),
        ),
        (
            &as_before,
            lab.list(),
            None,
            NOWHERE,
            "0123456789ab that its changes make is not here".to_owned(),
        ),
        (
            &as_before,
            vec![listed("#2", two, &[])],
            None,
            one,
            "#1 is not listed any more".to_owned(),
        ),
        (
            &as_before,
            lab.list_with([listed("#1", new, &[])]),
            None,
            one,
            "#1 is listed twice".to_owned(),
        ),
        (
            &as_before,
            with_first(listed("#1", new, &[])),
            None,
            one,
            format!(
                "#1 was checked at {} and is at {} now",
                short(one),
                short(new)
            ),
        ),
        (
            &as_before,
            with_first(listed("#1", "main", &[])),
            None,
            one,
            "the list of changes has #1 in a way that cannot be read".to_owned(),
        ),
        (
            &as_before,
            vec![
                listed("#1", one, &["#7"]),
                listed("#2", two, &[]),
                listed("#7", new, &[]),
            ],
            None,
            one,
            "#1 needs #7, which was not checked with it".to_owned(),
        ),
        (
            &as_before,
            with_first(listed("#1", one, &["#7"])),
            None,
            one,
            "#1 needs #7, which none of the changes brings".to_owned(),
        ),
        (
            &as_before,
            lab.list(),
            Some("item 9, Rates"),
            one,
            "#1 needs item 9, Rates, which none".to_owned(),
        ),
        (
            &as_before,
            with_first(listed("#1", one, &["#2"])),
            None,
            one,
            "in another order now: #2, #1".to_owned(),
        ),
        (
            &scenario("base_tag = \"v*\""),
            lab.list(),
            None,
            one,
            "no tag is like v*".to_owned(),
        ),
    ] {
        match lab.compared(scenario, &list, waits_for, whole) {
            Sameness::Changed { what } => match &what[..] {
                [one] => assert!(one.contains(&told), "{one}"),
                other => panic!("{other:?} for {told}"),
            },
            other @ (Sameness::Same | Sameness::Unknown { .. }) => panic!("{other:?} for {told}"),
        }
    }
}

#[test]
fn a_base_that_moved_makes_it_another_one_and_a_remote_that_is_silent_leaves_it_open() {
    let lab = Lab::new();
    let as_before = scenario("base = \"origin/main\"");
    let compared = || lab.compared(&as_before, &lab.list(), None, lab.at("#1"));
    let remote = &lab.bench.remote;
    fs::write(remote.join("more.txt"), "more\n").unwrap();
    git(remote, &["add", "."]);
    git(remote, &["commit", "-q", "-m", "More"]);
    let moved = compared();
    let to = commit(remote, "main");
    let told = format!(
        "its base was at {}, and origin/main is at {} now",
        &lab.base.as_str()[..12],
        &to.as_str()[..12]
    );
    assert_eq!(moved, Sameness::Changed { what: vec![told] });

    git(remote, &["update-ref", "refs/tags/v1", lab.base.as_str()]);
    let onto_a_release = scenario("base_tag = \"v*\"");
    let released = || lab.compared(&onto_a_release, &lab.list(), None, lab.at("#1"));
    assert_eq!(released(), Sameness::Same);
    git(remote, &["update-ref", "refs/tags/v2", "main"]);
    let after = released();
    let Sameness::Changed { what } = &after else {
        panic!("{after:?}");
    };
    assert!(what[0].contains("and v2 is at "), "{what:?}");

    fs::rename(remote, lab.bench.dir.path().join("away")).unwrap();
    for silent in [compared(), released()] {
        assert!(matches!(silent, Sameness::Unknown { .. }), "{silent:?}");
    }
}
