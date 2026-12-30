//! What an archive deletes, and what it keeps for whom.

use yw_code_model::publication::{
    ArchiveError, AskedKind, Checked, Moment, PublicationState, Retention, ShelfRetention,
    SnapshotArchive, SnapshotRef, Swept, Target,
};
use yw_code_store::{ViewKey, ViewName};

use crate::describing::{MODEL, describe, finish, shown};
use crate::evidence::build;
use crate::support::{Archive, Endless, Machine, branch, main_branch, publisher, revision, shelf};

const DAY: i64 = 24 * 60 * 60;

/// So long a branch stays to which nobody publishes.
const MONTH: i64 = 30 * DAY;

fn policy(project: &str, keep: u32) -> Retention {
    let kept = ShelfRetention {
        generations: keep,
        main: "main".into(),
        branches: ["claimed".to_owned()].into(),
    };
    Retention {
        shelves: [(shelf(project), kept)].into(),
        branch_seconds: u64::try_from(MONTH).unwrap(),
    }
}

fn sweep(archive: &Archive, project: &str, keep: u32, now: i64) -> Swept {
    let policy = policy(project, keep);
    archive.store.sweep(&policy, Moment(now)).unwrap()
}

/// The numbers of the generations of `main` that are there.
fn generations(archive: &Archive) -> Vec<u64> {
    let state = archive.state(&main_branch()).unwrap();
    let generations = state.generations.iter();
    generations.map(|generation| generation.number).collect()
}

fn is_gone(archive: &Archive, snapshot: &SnapshotRef) -> bool {
    match archive.open(snapshot) {
        Ok(_) => false,
        Err(ArchiveError::NoSnapshot) => true,
        Err(error) => panic!("{error:?}"),
    }
}

#[test]
fn facts_and_texts_go_once_no_generation_no_lease_and_no_publication_needs_them() {
    let archive = Archive::new();
    let (old, new) = (
        Machine::at('a', &[("src/a.rs", "fn old")]),
        Machine::at('b', &[("src/a.rs", "fn new")]),
    );
    let publish = |machine: &Machine| {
        let replaces = archive.state(&main_branch()).map(|state| state.pointer);
        let mut announced = machine.announce(main_branch(), replaces);
        announced.manifest.texts = true;
        let id = archive.prepare("alice", machine, &announced);
        archive.store.publish(&id, Moment(0)).unwrap()
    };
    publish(&old);
    let first = archive.named(&main_branch());
    publish(&new);

    // What the target names stays, however old it is.
    let go_back = |to| {
        let expected = archive.state(&main_branch()).unwrap().pointer;
        let (shelf, by) = (shelf("team"), publisher("carol"));
        let target = main_branch();
        let store = &archive.store;
        store.go_back(&shelf, &target, &by, &expected, to, Moment(1))
    };
    go_back(1).unwrap();
    assert_eq!(sweep(&archive, "team", 1, 2), Swept::default());
    go_back(2).unwrap();

    // So does what somebody reads; a shorter lease takes nothing from a longer one.
    archive.store.lease(&first, Moment(100)).unwrap();
    archive.store.lease(&first, Moment(50)).unwrap();
    assert_eq!(sweep(&archive, "team", 1, 99), Swept::default());
    assert_eq!(generations(&archive), [2, 1]);

    // A publisher is told that the facts are there, and may rely on it.
    let mut announced = old.announce(branch("topic"), None);
    announced.manifest.texts = true;
    let id = archive.begin("bob", &announced);
    for pack in old.promised() {
        archive.store.receive(&id, &pack, Moment(99)).unwrap();
    }
    let missing =
        |id| [AskedKind::Facts, AskedKind::Texts].map(|kind| archive.missing(id, kind).len());
    assert_eq!(missing(&id), [0, 0]);
    let swept = sweep(&archive, "team", 1, 100);
    let expected = Swept {
        generations: 1,
        ..Swept::default()
    };
    assert_eq!(swept, expected);
    assert!(is_gone(&archive, &first));
    let late = archive.store.lease(&first, Moment(200));
    assert!(matches!(late, Err(ArchiveError::NoSnapshot)), "{late:?}");
    assert_eq!(missing(&id), [0, 0]);
    assert_eq!(archive.store.check(&id, &Endless).unwrap(), Checked::Whole);
    assert_eq!(sweep(&archive, "team", 1, 100), Swept::default());

    archive.store.abandon(&id, Moment(100)).unwrap();
    let swept = sweep(&archive, "team", 1, 100);
    let expected = Swept {
        facts: 1,
        texts: 1,
        ..Swept::default()
    };
    assert_eq!(swept, expected);
    let id = archive.begin("bob", &announced);
    for pack in old.promised() {
        archive.store.receive(&id, &pack, Moment(100)).unwrap();
    }
    assert_eq!(missing(&id), [1, 1]);
}

#[test]
fn vectors_go_once_no_definition_of_a_kept_snapshot_has_them() {
    let archive = Archive::new();
    let machines = [
        Machine::at('a', &[("src/a.rs", "fn old"), ("src/b.rs", "fn send")]),
        Machine::at('b', &[("src/a.rs", "fn new"), ("src/b.rs", "fn send")]),
    ];
    for machine in &machines {
        archive.publish(&main_branch(), machine);
        let snapshot = archive.named(&main_branch());
        describe(&archive, &snapshot, MODEL);
        finish(&archive, &snapshot, MODEL);
    }
    let kept = archive.named(&main_branch());
    let before = shown(&archive, &kept, MODEL, 9);
    let expected = Swept {
        generations: 1,
        facts: 1,
        vectors: 1,
        ..Swept::default()
    };
    assert_eq!(sweep(&archive, "team", 1, 1), expected);
    assert_eq!(shown(&archive, &kept, MODEL, 9), before);
    assert_eq!(before.map(|shown| shown.len()), Some(2));
}

#[test]
fn the_base_of_a_branch_goes_a_day_later_when_there_is_no_branch() {
    let archive = Archive::new();
    let machine = Machine::at('a', &[("src/a.rs", "fn send")]);
    let base = |branch: &str| Target::BaseOf(branch.into());
    for target in [base("topic"), base("gone"), base("read"), branch("topic")] {
        archive.publish(&target, &machine);
    }
    let first = archive.named(&base("read"));
    let next = Machine::at('b', &[("src/a.rs", "fn draw")]);
    archive.publish(&base("read"), &next);
    archive.store.lease(&first, Moment(DAY + 1)).unwrap();
    // The branch may be on its way still.
    assert_eq!(sweep(&archive, "team", 1, DAY - 1), Swept::default());
    assert_eq!(sweep(&archive, "team", 1, DAY).generations, 1);
    // While somebody reads one of its generations, a target names one too.
    assert_eq!(sweep(&archive, "team", 1, DAY + 1).generations, 2);
    let targets = archive.store.targets(&shelf("team")).unwrap();
    let targets: Vec<_> = targets.into_iter().map(|state| state.target).collect();
    assert_eq!(targets, [branch("topic"), base("topic")]);
}

#[test]
fn a_branch_whose_work_is_over_goes_with_its_base_unless_somebody_holds_it() {
    let archive = Archive::new();
    let machine = Machine::at('a', &[("src/a.rs", "fn send")]);
    let base = |branch: &str| Target::BaseOf(branch.into());
    let names = ["main", "claimed", "over", "read", "used", "awaited"];
    for target in names.map(branch) {
        archive.publish(&target, &machine);
    }
    for target in ["over", "used", "late", "coming"].map(base) {
        archive.publish(&target, &machine);
    }
    let read = archive.named(&branch("read"));
    archive.store.lease(&read, Moment(MONTH + 9)).unwrap();
    // Whoever publishes what is there already works on the branch as well.
    for target in [branch("used"), base("late")] {
        assert!(
            archive
                .publish_at(&target, &machine, Moment(MONTH - 5))
                .was_there
        );
    }
    let next = Machine::at('b', &[("src/a.rs", "fn draw")]);
    let [awaited, _] = ["awaited", "coming"].map(|name| {
        let new = next.announce(branch(name), None);
        let store = &archive.store;
        let begun = store.begin(&shelf("team"), &publisher("bob"), &new, Moment(MONTH - 5));
        begun.unwrap().id
    });
    let targets = || {
        let targets = archive.store.targets(&shelf("team")).unwrap();
        targets.into_iter().map(|state| state.target)
    };

    assert_eq!(sweep(&archive, "team", 1, MONTH - 1), Swept::default());
    assert_eq!(sweep(&archive, "team", 1, MONTH).generations, 2);
    let mut expected = ["awaited", "claimed", "main", "read", "used"]
        .map(branch)
        .to_vec();
    expected.extend(["coming", "late", "used"].map(base));
    assert_eq!(targets().collect::<Vec<_>>(), expected);

    archive.store.abandon(&awaited, Moment(MONTH + 1)).unwrap();
    assert_eq!(sweep(&archive, "team", 1, MONTH + 8).generations, 1);
    assert!(!targets().any(|target| target == branch("awaited")));
    assert_eq!(sweep(&archive, "team", 1, MONTH + 9).generations, 1);
    assert!(is_gone(&archive, &read));
}

#[test]
fn the_base_of_a_branch_that_stays_is_kept_wherever_it_was_published() {
    let archive = Archive::new();
    let at = |commit| Machine::at(commit, &[("src/a.rs", "fn send")]);
    let publish_over = |target: Target, commit, base| {
        let machine = at(commit);
        let replaces = archive.state(&target).map(|state| state.pointer);
        let mut new = machine.announce(target, replaces);
        new.base = Some(revision(base));
        let id = archive.prepare("alice", &machine, &new);
        archive.store.publish(&id, Moment(0)).unwrap();
    };
    for commit in ['a', 'b', 'c', 'd'] {
        archive.publish(&main_branch(), &at(commit));
    }
    publish_over(branch("claimed"), 'e', 'a');
    publish_over(branch("claimed"), 'f', 'b');
    publish_over(branch("topic"), '1', 'c');
    // Nothing was done on this one yet, so it is its own base.
    publish_over(branch("fresh"), '2', '2');
    // The base of a branch answers for that branch alone, so the claimed one does not keep this one.
    archive.publish(&Target::BaseOf("left".into()), &at('b'));
    // Its publisher found the first commit of `main` there, and does not send it.
    let mut coming = at('3').announce(branch("coming"), None);
    coming.base = Some(revision('a'));
    let coming = archive.begin("bob", &coming);

    // The generation that left `main` at its first commit goes.
    assert_eq!(sweep(&archive, "team", 1, 1).generations, 1);
    assert_eq!(generations(&archive), [4, 3, 2, 1]);
    // That commit goes too once nobody publishes a branch that left there.
    archive.store.abandon(&coming, Moment(1)).unwrap();
    assert_eq!(sweep(&archive, "team", 1, 1).generations, 1);
    assert_eq!(generations(&archive), [4, 3, 2]);
    // So does the base of a branch whose work is over.
    assert_eq!(sweep(&archive, "team", 1, MONTH).generations, 4);
    assert_eq!(generations(&archive), [4, 2]);
}

#[test]
fn of_a_base_that_was_published_more_than_once_the_generation_stays_that_is_compared_with() {
    let archive = Archive::new();
    let base = Machine::at('a', &[("src/a.rs", "fn send")]);
    archive.publish(&main_branch(), &base);
    for artifact in ["first", "second"] {
        let source = build("linux", artifact);
        let store = &base.kept.store;
        store
            .replace_bindings(&base.key, &source, &revision('a'), &[], &[])
            .unwrap();
        archive.publish(&main_branch(), &base);
    }
    let next = Machine::at('b', &[("src/a.rs", "fn draw")]);
    archive.publish(&main_branch(), &next);
    let mut new = next.announce(branch("claimed"), None);
    new.base = Some(revision('a'));
    let id = archive.prepare("alice", &next, &new);
    archive.store.publish(&id, Moment(0)).unwrap();
    assert_eq!(generations(&archive), [4, 3, 2, 1]);

    sweep(&archive, "team", 1, 1);
    assert_eq!(generations(&archive), [4, 3]);
}

#[test]
fn a_publication_that_nobody_touched_for_a_day_is_given_up() {
    let archive = Archive::new();
    let machine = Machine::at('a', &[("src/a.rs", "fn send")]);
    let new = machine.announce(main_branch(), None);
    let left = archive.begin("alice", &new);
    let used = archive.begin("bob", &new);
    archive
        .store
        .receive(&used, &machine.promised()[0], Moment(1))
        .unwrap();
    let abandoned = || {
        let publications = archive.store.publications(&shelf("team")).unwrap();
        let abandoned = publications
            .into_iter()
            .filter(|one| one.state == PublicationState::Abandoned);
        abandoned.map(|one| one.id).collect::<Vec<_>>()
    };
    assert_eq!(sweep(&archive, "team", 1, DAY - 1).publications, 0);
    assert_eq!(sweep(&archive, "team", 1, DAY).publications, 1);
    assert_eq!(abandoned(), [left]);
}

#[test]
fn everything_of_a_shelf_that_is_not_named_goes_and_nothing_of_another() {
    let archive = Archive::new();
    let machine = Machine::at('a', &[("src/a.rs", "fn send")]);
    archive.publish(&main_branch(), &machine);
    let team = archive.named(&main_branch());
    let open = archive.begin("bob", &machine.announce(branch("topic"), None));

    // It was made or used after the names were listed.
    assert_eq!(sweep(&archive, "other", 1, 0), Swept::default());
    assert!(!is_gone(&archive, &team));
    assert_eq!(sweep(&archive, "team", 1, 1), Swept::default());
    assert!(!is_gone(&archive, &team));

    // A sweep that is broken off is finished by the next one, and nothing is found meanwhile.
    let database = archive.database();
    database
        .execute_batch(
            "CREATE TRIGGER broken BEFORE DELETE ON facts
                BEGIN SELECT RAISE(ABORT, 'the server ended'); END",
        )
        .unwrap();
    let policy = policy("other", 1);
    assert!(archive.store.sweep(&policy, Moment(1)).is_err());
    assert!(is_gone(&archive, &team));
    database.execute_batch("DROP TRIGGER broken").unwrap();
    assert_eq!(sweep(&archive, "other", 1, 1).shelves, 1);
    assert_eq!(archive.store.targets(&shelf("team")).unwrap(), []);
    let found = archive.store.abandon(&open, Moment(2));
    assert!(
        matches!(found, Err(ArchiveError::NoPublication)),
        "{found:?}"
    );
    let anew = archive.begin("alice", &machine.announce(main_branch(), None));
    assert_eq!(archive.send(&anew, &machine).len(), 1);
}

#[test]
fn no_view_is_deleted_that_is_published_or_on_its_way() {
    let archive = Archive::new();
    let machine = Machine::at('a', &[("src/a.rs", "fn send")]);
    archive.publish(&main_branch(), &machine);
    let other = Machine::at('b', &[("src/b.rs", "fn draw")]);
    let new = other.announce(branch("topic"), None);
    let id = archive.begin("bob", &new);
    archive.send(&id, &other);

    let published = archive.named(&main_branch());
    let key = ViewKey {
        shelf: published.shelf.clone(),
        name: ViewName::Snapshot(published.snapshot),
    };
    archive.store.forget(&key).unwrap();
    let pruned = archive.store.prune(&[]).unwrap();

    assert_eq!((pruned.views, pruned.facts), (0, 0));
    assert!(!is_gone(&archive, &published));
    assert_eq!(archive.store.check(&id, &Endless).unwrap(), Checked::Whole);
}
