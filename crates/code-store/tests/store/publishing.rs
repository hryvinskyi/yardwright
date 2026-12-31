//! How a target turns from one snapshot to the next.

use std::sync::Barrier;
use std::thread;

use yw_code_model::names::BuildId;
use yw_code_model::publication::{
    ArchiveError, Checked, Moment, Move, Pointer, PublicationState, Published, Refusal,
    SnapshotArchive, SnapshotReads, StateRefused, Target,
};
use yw_code_model::reader::GraphReader;
use yw_code_model::snapshot::Layer;

use crate::support::{Archive, Endless, Machine, branch, main_branch, publisher, revision, shelf};

/// A commit whose two files say the same number.
fn numbered(commit: char, number: u32) -> Machine {
    Machine::at(
        commit,
        &[
            ("src/a.rs", &format!("fn a{number}")),
            ("src/b.rs", &format!("fn b{number}\ncall a{number}")),
        ],
    )
}

/// The names of all declarations.
fn names(reader: &dyn GraphReader) -> Vec<String> {
    let rows = reader.declarations_starting("", 9).unwrap().rows;
    rows.into_iter().map(|row| row.qualified).collect()
}

fn pointer(generation: u64, moved: u64, commit: char) -> Pointer {
    Pointer {
        generation,
        moved,
        revision: revision(commit),
    }
}

#[test]
fn of_two_publications_from_one_generation_the_first_wins_and_readers_see_whole_snapshots() {
    let archive = Archive::new();
    let (first, second, third) = (numbered('a', 1), numbered('b', 2), numbered('c', 3));
    archive.publish(&main_branch(), &first);
    let begun = Some(pointer(1, 1, 'a'));
    let ids = [("alice", &second), ("bob", &third)].map(|(by, machine)| {
        let new = machine.announce(main_branch(), begun.clone());
        archive.prepare(by, machine, &new)
    });
    let before = archive.open(&archive.named(&main_branch())).unwrap();

    let start = Barrier::new(3);
    let (ended, seen) = thread::scope(|scope| {
        let publishing = ids.each_ref().map(|id| {
            let (start, archive) = (&start, &archive);
            scope.spawn(move || {
                // Each has the file open for itself, as two processes would.
                let store = archive.again();
                start.wait();
                store.publish(id, Moment(7))
            })
        });
        let reading = scope.spawn(|| {
            start.wait();
            let mut seen = Vec::new();
            loop {
                let state = archive.state(&main_branch()).unwrap();
                let snapshot = archive.numbered(&state, state.pointer.generation);
                seen.push(names(&*archive.open(&snapshot).unwrap()));
                if state.pointer.generation > 1 {
                    return seen;
                }
            }
        });
        let ended = publishing.map(|publishing| publishing.join().unwrap());
        (ended, reading.join().unwrap())
    });

    let (commit, won, lost) = match &ended {
        [Ok(won), Err(lost)] => ('b', won, lost),
        [Err(lost), Ok(won)] => ('c', won, lost),
        both => panic!("one of them wins: {both:?}"),
    };
    let now = pointer(2, 2, commit);
    assert_eq!((won.generation, &won.pointer), (2, &now));
    assert!(
        matches!(lost, ArchiveError::Moved { now: Some(told) } if *told == now),
        "{lost:?}"
    );
    let whole = [1, 2, 3].map(|number| [format!("a{number}"), format!("b{number}")]);
    assert!(
        seen.iter()
            .all(|seen| whole.iter().any(|whole| seen == whole)),
        "{seen:?}"
    );
    assert_eq!(names(&*before), whole[0], "a reader keeps its snapshot");
    let states = archive.store.publications(&shelf("team")).unwrap();
    let refused = PublicationState::Refused {
        reason: Refusal::Moved,
    };
    let turned_down = states.iter().filter(|one| one.state == refused);
    assert_eq!(turned_down.count(), 1);
}

#[test]
fn a_step_whose_answer_was_lost_is_done_once_however_often_it_is_asked_for() {
    let archive = Archive::new();
    let machine = numbered('a', 1);
    let new = machine.announce(main_branch(), None);
    let id = archive.begin("alice", &new);
    let packs = machine.promised();
    archive.store.receive(&id, &packs[0], Moment(1)).unwrap();

    // The publisher and the server begin again in the middle.
    let store = archive.again();
    let by = publisher("alice");
    let again = store.begin(&shelf("team"), &by, &new, Moment(2)).unwrap();
    assert_eq!(again.id, id);
    assert!(store.receive(&id, &packs[0], Moment(2)).unwrap().was_there);
    archive.send(&id, &machine);
    assert_eq!(store.check(&id, &Endless).unwrap(), Checked::Whole);
    assert_eq!(
        archive.again().check(&id, &Endless).unwrap(),
        Checked::Whole
    );

    let first = store.publish(&id, Moment(3)).unwrap();
    let now = pointer(1, 1, 'a');
    assert_eq!(
        first,
        Published {
            generation: 1,
            pointer: now.clone(),
            was_there: false
        }
    );
    let again = archive.again().publish(&id, Moment(4)).unwrap();
    assert_eq!((again.generation, again.was_there), (1, true));
    assert_eq!(
        store
            .begin(&shelf("team"), &by, &new, Moment(5))
            .unwrap()
            .id,
        id
    );
    let state = archive.state(&main_branch()).unwrap();
    assert_eq!((state.pointer, state.generations.len()), (now, 1));
}

#[test]
fn a_switch_that_breaks_off_leaves_the_target_as_it_was() {
    let archive = Archive::new();
    archive.publish(&main_branch(), &numbered('a', 1));
    let before = archive.state(&main_branch());
    let machine = numbered('b', 2);
    let new = machine.announce(main_branch(), Some(pointer(1, 1, 'a')));
    let id = archive.prepare("alice", &machine, &new);

    let database = archive.database();
    for table in ["generations", "moves", "publications"] {
        let event = if table == "publications" {
            "UPDATE OF state"
        } else {
            "INSERT"
        };
        let broken = format!(
            "CREATE TRIGGER broken AFTER {event} ON {table}
                BEGIN SELECT RAISE(ABORT, 'the connection ended'); END"
        );
        database.execute_batch(&broken).unwrap();
        assert!(archive.store.publish(&id, Moment(1)).is_err(), "{table}");
        assert_eq!(archive.state(&main_branch()), before, "{table}");
        database.execute_batch("DROP TRIGGER broken").unwrap();
    }
    assert_eq!(
        archive.again().publish(&id, Moment(1)).unwrap().generation,
        2
    );
}

#[test]
fn a_pointer_that_went_away_and_came_back_is_not_the_one_that_was_seen() {
    let archive = Archive::new();
    archive.publish(&main_branch(), &numbered('a', 1));
    archive.publish(&main_branch(), &numbered('b', 2));
    let seen = archive.state(&main_branch()).unwrap().pointer;
    let machine = numbered('c', 3);
    let new = machine.announce(main_branch(), Some(seen.clone()));
    let id = archive.prepare("alice", &machine, &new);

    let (shelf, by) = (shelf("team"), publisher("carol"));
    let back = |expected: &Pointer, to| {
        let target = main_branch();
        archive
            .store
            .go_back(&shelf, &target, &by, expected, to, Moment(8))
    };
    let first = back(&seen, 1).unwrap();
    assert_eq!(first, pointer(1, 3, 'a'));
    let named = archive.open(&archive.named(&main_branch())).unwrap();
    assert_eq!(names(&*named), ["a1", "b1"]);
    assert!(
        matches!(back(&seen, 1), Err(ArchiveError::Moved { now: Some(now) }) if now == first),
        "what somebody saw before is no reason to go back"
    );
    assert!(matches!(back(&first, 9), Err(ArchiveError::NoGeneration)));
    let second = back(&first, 2).unwrap();
    assert_eq!(second, pointer(2, 4, 'b'));

    let refused = archive.store.publish(&id, Moment(9));
    assert!(
        matches!(&refused, Err(ArchiveError::Moved { now: Some(now) }) if *now == second),
        "{refused:?}"
    );
    // What went back is remembered as what was published is.
    let moves = archive.state(&main_branch()).unwrap().moves;
    let told = |moved: &Move| (moved.moved, moved.generation, moved.back);
    let expected = [(4, 2, true), (3, 1, true), (2, 2, false), (1, 1, false)];
    assert_eq!(moves.iter().map(told).collect::<Vec<_>>(), expected);
    assert_eq!(
        moves[0],
        Move {
            moved: 4,
            generation: 2,
            by,
            at: Moment(8),
            replaced: Some(revision('a')),
            out_of_order: true,
            back: true,
        }
    );
}

#[test]
fn a_generation_says_what_it_is_of_and_who_put_it_in_the_place_of_what() {
    let archive = Archive::new();
    archive.publish(&main_branch(), &numbered('b', 2));
    let machine = numbered('a', 1);
    let mut new = machine.announce(main_branch(), Some(pointer(1, 1, 'b')));
    new.out_of_order = true;
    new.base = Some(revision('c'));
    new.manifest.inputs.build = Some(BuildId::parse("linux").unwrap());
    let id = archive.prepare("bob", &machine, &new);
    archive.store.publish(&id, Moment(70)).unwrap();

    let state = archive.state(&main_branch()).unwrap();
    let newest = &state.generations[0];
    assert_eq!((newest.number, newest.files), (2, 2));
    assert_eq!(newest.bytes, 5 + 13);
    assert_eq!(newest.revision, revision('a'));
    assert_eq!(newest.base, Some(revision('c')));
    let expected = Move {
        moved: 2,
        generation: 2,
        by: publisher("bob"),
        at: Moment(70),
        replaced: Some(revision('b')),
        out_of_order: true,
        back: false,
    };
    assert_eq!(state.moves[0], expected);
    let named = archive.named(&main_branch());
    let sent = SnapshotReads::manifest(&archive.store, &named).unwrap();
    assert_eq!(sent, new.manifest);
    let reader = archive.open(&named).unwrap();
    let version = reader.version();
    assert_eq!(version.layer, Layer::Published { generation: 2 });
    assert_eq!(version.snapshot, newest.snapshot);
    assert_eq!(newest.coverage, reader.coverage().unwrap());
}

#[test]
fn what_a_target_names_already_makes_no_new_generation_whoever_sends_it() {
    let archive = Archive::new();
    let machine = numbered('a', 1);
    archive.publish(&main_branch(), &machine);
    let before = archive.state(&main_branch());

    // Somebody else who saw no publication at all sends the same, and is asked for no facts.
    let new = machine.announce(main_branch(), None);
    let id = archive.begin("bob", &new);
    assert_eq!(archive.send(&id, &machine), []);
    assert_eq!(archive.store.check(&id, &Endless).unwrap(), Checked::Whole);
    let published = archive.store.publish(&id, Moment(9)).unwrap();
    assert_eq!((published.generation, published.was_there), (1, true));
    assert_eq!(archive.state(&main_branch()), before);

    // Another target has generations of its own.
    let base = Target::BaseOf("main".into());
    assert!(!archive.publish(&base, &machine).was_there);
    assert_ne!(archive.named(&base), archive.named(&main_branch()));
}

#[test]
fn what_a_target_names_already_takes_the_base_that_it_is_sent_with_last() {
    let archive = Archive::new();
    let machine = numbered('e', 1);
    let topic = branch("topic");
    archive.publish(&topic, &machine);
    let before = archive.state(&topic).unwrap();

    // The third asks for the very publication that the first one was.
    for base in ['a', 'b', 'a'] {
        let mut new = machine.announce(topic.clone(), Some(before.pointer.clone()));
        new.base = Some(revision(base));
        let (store, by) = (&archive.store, publisher("alice"));
        let begun = store.begin(&shelf("team"), &by, &new, Moment(1)).unwrap();
        if begun.state.is_open() {
            archive.send(&begun.id, &machine);
            assert_eq!(store.check(&begun.id, &Endless).unwrap(), Checked::Whole);
        }
        let published = store.publish(&begun.id, Moment(1)).unwrap();
        assert_eq!((published.generation, published.was_there), (1, true));
        let mut expected = before.clone();
        expected.generations[0].base = Some(revision(base));
        assert_eq!(archive.state(&topic), Some(expected));
    }
}

#[test]
fn nothing_is_published_before_it_was_checked_or_after_it_was_given_up() {
    let archive = Archive::new();
    let machine = numbered('a', 1);
    let id = archive.begin("alice", &machine.announce(main_branch(), None));
    archive.send(&id, &machine);
    let publish = || archive.store.publish(&id, Moment(1));
    let not_checked = |ended| matches!(ended, Err(ArchiveError::State(StateRefused::NotChecked)));
    assert!(not_checked(publish()));

    archive.store.abandon(&id, Moment(1)).unwrap();
    archive.store.abandon(&id, Moment(2)).unwrap();
    assert!(matches!(
        publish(),
        Err(ArchiveError::State(StateRefused::Ended))
    ));
    assert_eq!(archive.state(&main_branch()), None);
    // What was given up is begun anew, and what had arrived for it is there still.
    let anew = archive.begin("alice", &machine.announce(main_branch(), None));
    assert_ne!(anew, id);
    assert_eq!(archive.send(&anew, &machine), []);
}

#[test]
fn two_projects_with_one_repository_id_publish_apart() {
    let archive = Archive::new();
    let machine = numbered('a', 1);
    archive.publish(&branch("secret"), &machine);
    let named = archive.named(&branch("secret"));

    let other = shelf("other");
    let store = &archive.store;
    assert_eq!(store.targets(&other).unwrap(), []);
    assert_eq!(store.publications(&other).unwrap(), []);
    let mut snapshot = named;
    snapshot.shelf = other.clone();
    assert!(matches!(
        archive.open(&snapshot),
        Err(ArchiveError::NoSnapshot)
    ));
    let new = machine.announce(main_branch(), None);
    let begun = store
        .begin(&other, &publisher("alice"), &new, Moment(0))
        .unwrap();
    // It is asked for the same facts as if nobody had sent them.
    let asked = archive.send(&begun.id, &machine);
    assert_eq!(asked.len(), 2);
    let mut elsewhere = begun.id;
    elsewhere.shelf = shelf("team");
    let found = store.publish(&elsewhere, Moment(1));
    assert!(
        matches!(found, Err(ArchiveError::NoPublication)),
        "{found:?}"
    );
}
