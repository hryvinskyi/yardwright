//! Where changes stand in the history, with real git.

use std::fs;
use std::path::Path;

use yw_candidate::{ChangeName, Need, Needed, Revision};
use yw_domain::commit::CommitSha;
use yw_run_local::{
    ListedChange, Misplaced, PlacedChanges, PlacingError, ReleaseBase, named_changes,
    place_changes, title_of,
};

use crate::assembled_commits::{bench, change, commit};
use crate::trees::{Bench, git};

fn name(text: &str) -> ChangeName {
    ChangeName::parse(text).unwrap()
}

fn listed(id: &str, at: &str, needs: &[&str]) -> ListedChange {
    ListedChange {
        name: name(id),
        revision: Revision::parse(at).unwrap(),
        needs: needs.iter().map(|one| name(one)).collect(),
        item: None,
        title: None,
    }
}

fn place(
    bench: &Bench,
    base: &str,
    changes: &[ListedChange],
) -> Result<PlacedChanges, Vec<Misplaced>> {
    let base = match base.strip_prefix("tag ") {
        Some(pattern) => ReleaseBase::Tag(pattern.to_owned()),
        None => ReleaseBase::Ref(base.to_owned()),
    };
    match place_changes(&bench.trees, &base, changes) {
        Ok(placed) => Ok(placed),
        Err(PlacingError::Misplaced(wrong)) => Err(wrong),
        Err(PlacingError::Git(error)) => panic!("{error}"),
    }
}

/// What each change needs, with where that is known from.
fn needs(placed: &PlacedChanges) -> Vec<(&str, Vec<String>)> {
    let told = |need: &Need| match &need.of {
        Needed::Change(other) => format!("{other}: {}", need.known_from),
        Needed::Outside(what) => panic!("{what}"),
    };
    let changes = placed.changes.iter();
    changes
        .map(|one| (one.name.as_str(), one.needs.iter().map(told).collect()))
        .collect()
}

#[test]
fn a_change_needs_those_whose_commits_it_holds_and_those_the_project_names() {
    let bench = bench();
    let old = commit(&bench.checkout, "origin/main~1");
    let one = change(&bench, "one", "main", "one.txt", "one\n");
    let two = change(&bench, "two", "one", "two.txt", "two\n");
    let list = [
        listed("#2", two.as_str(), &["#4"]),
        listed("#1", one.as_str(), &[]),
        // The same commit under another name comes before neither.
        listed("#1 again", one.as_str(), &[]),
        listed("#4", old.as_str(), &[]),
    ];
    let placed = place(&bench, "origin/main", &list).unwrap();
    let by_git = |other: &str| format!("{other}: git: its history holds the other");
    assert_eq!(
        needs(&placed),
        [
            (
                "#2",
                vec![
                    by_git("#1"),
                    by_git("#1 again"),
                    "#4: the list of changes says so".to_owned()
                ]
            ),
            ("#1", vec![]),
            ("#1 again", vec![]),
            ("#4", vec![]),
        ]
    );
    let in_base = placed.changes.iter().map(|one| one.is_in_base);
    assert_eq!(in_base.collect::<Vec<_>>(), [false, false, false, true]);
    assert_eq!(placed.base.name, "origin/main");
    let main = commit(&bench.remote, "main");
    assert_eq!(placed.base.revision.as_str(), main.as_str());
}

#[test]
fn a_change_that_began_before_the_last_release_goes_onto_that_release() {
    let bench = bench();
    let old = change(&bench, "old", "main~1", "old.txt", "old\n");
    let list = [listed("#1", old.as_str(), &[])];
    let tag = |dir: &Path, name: &str, at: &str| {
        git(dir, &["update-ref", &format!("refs/tags/{name}"), at]);
    };
    tag(&bench.checkout, "v9", "origin/main~1");
    let base = || place(&bench, "tag v*", &list).unwrap().base;
    assert_eq!(base().name, "v9");

    // The checkout has not fetched this one.
    tag(&bench.remote, "v10", "main");
    let placed = base();
    assert_eq!(placed.name, "v10");
    let released = commit(&bench.remote, "main");
    assert_eq!(placed.revision.as_str(), released.as_str());

    let none = place(&bench, "tag w*", &list).unwrap_err();
    assert_eq!(none, [Misplaced::NoTag("w*".to_owned())]);
    fs::rename(&bench.remote, bench.dir.path().join("away")).unwrap();
    let silent = place(&bench, "tag v*", &list).unwrap_err();
    assert_eq!(silent, [Misplaced::TagsNotRead("v*".to_owned())]);
}

#[test]
fn the_last_release_is_asked_of_the_only_remote_whatever_it_is_called() {
    let bench = bench();
    let far = &bench.remote;
    git(&bench.checkout, &["remote", "rename", "origin", "upstream"]);
    git(
        &bench.checkout,
        &["update-ref", "refs/tags/v9", "upstream/main~1"],
    );
    for (name, on) in [("one", "main"), ("release", "main")] {
        git(far, &["checkout", "-q", "-b", name, on]);
        git(far, &["commit", "-q", "--allow-empty", "-m", name]);
    }
    git(far, &["update-ref", "refs/tags/v10", "release"]);
    let list = [listed("#1", commit(far, "one").as_str(), &[])];
    let placed = place(&bench, "tag v*", &list).unwrap();
    assert_eq!(placed.base.name, "v10");

    let there = bench.remote.to_str().unwrap();
    git(&bench.checkout, &["remote", "add", "fork", there]);
    let remotes = vec!["fork".to_owned(), "upstream".to_owned()];
    let nobody_says = Misplaced::NoRemoteOfTags {
        pattern: "v*".to_owned(),
        remotes: remotes.clone(),
    };
    assert_eq!(place(&bench, "tag v*", &list).unwrap_err(), [nobody_says]);
    git(far, &["commit", "-q", "--allow-empty", "-m", "Not fetched"]);
    let later = commit(far, "release");
    let not_asked = Misplaced::NoRemoteToAsk {
        change: name("#2"),
        revision: Revision::parse(later.as_str()).unwrap(),
        remotes,
    };
    let list = [listed("#2", later.as_str(), &[])];
    assert_eq!(place(&bench, "tag v*", &list).unwrap_err(), [not_asked]);
}

#[test]
fn a_tag_is_no_branch_of_a_remote_that_is_called_like_its_first_part() {
    let bench = bench();
    let far = &bench.remote;
    let elsewhere = bench.dir.path().join("elsewhere");
    git(
        &bench.checkout,
        &["init", "-q", elsewhere.to_str().unwrap()],
    );
    git(
        &bench.checkout,
        &["remote", "add", "web", elsewhere.to_str().unwrap()],
    );
    for name in ["one", "release"] {
        git(far, &["checkout", "-q", "-b", name, "main"]);
        git(far, &["commit", "-q", "--allow-empty", "-m", name]);
    }
    git(far, &["update-ref", "refs/tags/web/v3", "release"]);
    let list = [listed("#1", commit(far, "one").as_str(), &[])];
    let placed = place(&bench, "tag web/v*", &list).unwrap();
    assert_eq!(placed.base.name, "web/v3");
}

#[test]
fn a_tag_with_a_word_that_is_not_known_is_placed_by_its_commit() {
    let bench = bench();
    let far = &bench.remote;
    let tag = |name: &str, at: &str| {
        git(far, &["update-ref", &format!("refs/tags/{name}"), at]);
    };
    let last = || place(&bench, "tag v*", &[]).map(|placed| placed.base.name);
    tag("v2.0-tryout1", "main~1");
    tag("v2.0-same", "main");
    tag("v2.0", "main");
    assert_eq!(last().unwrap(), "v2.0");
    for fix in ["v2.0-hf1", "v2.0-hf2"] {
        git(far, &["checkout", "-q", "-B", "fixes"]);
        git(far, &["commit", "-q", "--allow-empty", "-m", fix]);
        tag(fix, "fixes");
        assert_eq!(last().unwrap(), fix);
    }

    git(far, &["checkout", "-q", "-b", "aside", "main~1"]);
    git(far, &["commit", "-q", "--allow-empty", "-m", "Aside"]);
    tag("v2.0-aside", "aside");
    let in_no_order = Misplaced::TagsInNoOrder {
        one: "v2.0-aside".to_owned(),
        other: "v2.0-hf2".to_owned(),
    };
    assert_eq!(last().unwrap_err(), [in_no_order]);
    git(far, &["checkout", "-q", "fixes"]);
    git(far, &["merge", "-q", "--no-edit", "aside"]);
    tag("v2.0-whole", "fixes");
    assert_eq!(last().unwrap(), "v2.0-whole");
    tag("v2.0.1", "main");
    assert_eq!(last().unwrap(), "v2.0.1");
}

#[test]
fn of_tags_with_different_words_that_are_not_known_the_last_is_the_one_that_holds_the_rest() {
    let bench = bench();
    let far = &bench.remote;
    let tag = |name: &str, at: &str| {
        git(far, &["update-ref", &format!("refs/tags/{name}"), at]);
    };
    let last = || place(&bench, "tag v*", &[]).map(|placed| placed.base.name);
    for (later, earlier) in [("v2.0-acme", "v2.0-globex"), ("v2.0-globex", "v2.0-acme")] {
        tag(later, "main");
        tag(earlier, "main~1");
        assert_eq!(last().unwrap(), later);
    }
}

#[test]
fn a_tag_that_stands_for_no_commit_is_no_release_and_keeps_no_other_from_being_the_last() {
    let bench = bench();
    let far = &bench.remote;
    let tag = |name: &str, at: &str| {
        git(far, &["update-ref", &format!("refs/tags/{name}"), at]);
    };
    let last = || place(&bench, "tag v*", &[]).map(|placed| placed.base.name);
    tag("v2.0-notes", "main:lines.txt");
    tag("v3.0", "main^{tree}");
    assert_eq!(last().unwrap_err(), [Misplaced::NoTag("v*".to_owned())]);
    tag("v2.0", "main");
    assert_eq!(last().unwrap(), "v2.0");
}

#[test]
fn all_changes_that_are_nowhere_are_named_at_once() {
    let bench = bench();
    let gone = "0123456789abcdef0123456789abcdef01234567";
    let list = [listed("#1", gone, &[]), listed("#2", gone, &[])];
    let wrong = place(&bench, "origin/main", &list).unwrap_err();
    let nowhere = |id| Misplaced::NoSuchRevision {
        change: name(id),
        revision: Revision::parse(gone).unwrap(),
    };
    assert_eq!(wrong, [nowhere("#1"), nowhere("#2")]);

    let one = change(&bench, "one", "main", "one.txt", "one\n");
    let list = [listed("#1", one.as_str(), &[])];
    let wrong = |base: &str| place(&bench, base, &list).unwrap_err();
    assert_eq!(wrong("gone"), [Misplaced::NoBase("gone".to_owned())]);
    let not_fetched = [Misplaced::NotFetched("origin/gone".to_owned())];
    assert_eq!(wrong("origin/gone"), not_fetched);

    git(&bench.remote, &["checkout", "-q", "--orphan", "alone"]);
    git(
        &bench.remote,
        &["commit", "-q", "--allow-empty", "-m", "Alone"],
    );
    let alone = commit(&bench.remote, "alone");
    let wrong = place(&bench, "origin/main", &[listed("#3", alone.as_str(), &[])]);
    let unrelated = Misplaced::Unrelated {
        change: name("#3"),
        base: "origin/main".to_owned(),
    };
    assert_eq!(wrong.unwrap_err(), [unrelated]);
}

#[test]
fn a_person_names_changes_by_anything_that_git_understands() {
    let bench = bench();
    let one = change(&bench, "one", "main", "one.txt", "one\n");
    // The remote has a newer commit than the checkout knows of.
    git(&bench.remote, &["checkout", "-q", "one"]);
    git(
        &bench.remote,
        &["commit", "-q", "--allow-empty", "-m", "Newer\n\nMore."],
    );
    let newer = commit(&bench.remote, "one");
    let short: String = one.as_str().chars().take(10).collect();
    let found =
        |names: &[&str]| named_changes(&bench.trees, names.iter().map(|one| name(one)).collect());
    let changes = found(&[&short, "origin/one"]).unwrap();
    let at: Vec<&str> = changes.iter().map(|one| one.revision.as_str()).collect();
    let expected: [&CommitSha; 2] = [&one, &newer];
    assert_eq!(at, expected.map(CommitSha::as_str));
    assert_eq!(title_of(&bench.trees, &changes[1]).unwrap(), "Newer");
    let mut titled = changes[1].clone();
    titled.title = Some("Totals of a cart".to_owned());
    assert_eq!(title_of(&bench.trees, &titled).unwrap(), "Totals of a cart");
    let wrong = found(&["one-more", "--all", &short]).unwrap_err();
    let PlacingError::Misplaced(wrong) = wrong else {
        panic!("{wrong}");
    };
    let nothing = ["one-more", "--all"].map(|one| Misplaced::NoSuchChange(name(one)));
    assert_eq!(wrong, nothing);
}
