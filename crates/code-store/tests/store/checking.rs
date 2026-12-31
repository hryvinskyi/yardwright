//! What keeps a snapshot from being published.

use std::cell::Cell;
use std::collections::BTreeMap;

use yw_code_model::digest::{Digest, digest_of_rows};
use yw_code_model::evidence::TestResult;
use yw_code_model::facts::{GrammarVersion, LocalId};
use yw_code_model::gaps::StopReason;
use yw_code_model::names::{BuildId, Language};
use yw_code_model::publication::{
    ArchiveError, AskedKind, BindingRow, Checked, CoveredEntry, FactsEnd, Fault, FileEntry, Moment,
    NewPublication, ObservationRow, Pack, PackKind, PackRows, PackSummary, PublicationId, Refusal,
    SnapshotArchive, StateRefused, Target, WitnessRow,
};
use yw_code_model::reader::{
    BindingSource, BindingTarget, Budget, CoverageLevel, LanguageCoverage,
};
use yw_code_store::{BoundPair, ObservedRun};

use crate::support::{
    Archive, Checkout, Endless, Machine, Reading, branch, main_branch, path, places, revision,
};

const FILES: [(&str, &str); 2] = [("src/a.rs", "fn send\nfn draw"), ("src/b.rs", "call send")];

fn build(artifact: &str) -> BindingSource {
    BindingSource::Build {
        build: BuildId::parse("linux").unwrap(),
        indexer: "indexer".into(),
        version: "1".into(),
        artifact: Digest::of(artifact.as_bytes()),
    }
}

fn end(checkout: &Checkout, file: &str, local: u32) -> FactsEnd {
    FactsEnd {
        path: path(file),
        facts: checkout.digest(file),
        local: LocalId(local),
    }
}

/// A machine whose call in `src/b.rs` a build bound to one of the declarations of `src/a.rs`, and a
/// report saw `send` run.
fn bound_to(target: u32) -> Machine {
    let machine = Machine::at('a', &FILES);
    let checkout = &machine.checkout;
    let pair = BoundPair {
        reference: end(checkout, "src/b.rs", 0),
        target: BindingTarget::Here(end(checkout, "src/a.rs", target)),
    };
    let covered = [checkout.covered("src/b.rs")];
    let store = &machine.kept.store;
    store
        .replace_bindings(&machine.key, &build("1"), &revision('a'), &covered, &[pair])
        .unwrap();
    let run = ObservedRun {
        target: end(checkout, "src/a.rs", 0),
        test: None,
        result: TestResult::Passed,
    };
    store
        .replace_observations(&machine.key, &Digest::of(b"report"), &revision('a'), &[run])
        .unwrap();
    machine
}

/// What a publisher says and what it sends.
struct Sent {
    new: NewPublication,
    packs: Vec<Pack>,
    /// How many of the facts that are asked for come.
    facts: usize,
    checkout: Checkout,
}

impl Sent {
    /// Announces the packs as they are now.
    fn announce(&mut self) {
        let mut kinds: BTreeMap<PackKind, Vec<(Digest, u64)>> = BTreeMap::new();
        for pack in &self.packs {
            let digest = Digest::of(pack.encode().unwrap().as_bytes());
            let rows = u64::try_from(pack.rows.len()).unwrap();
            kinds.entry(pack.kind()).or_default().push((digest, rows));
        }
        let summaries = kinds.into_iter();
        self.new.manifest.packs = summaries
            .map(|(kind, packs)| (kind, PackSummary::of(packs)))
            .collect();
    }

    fn files(&mut self) -> &mut Vec<FileEntry> {
        let mut packs = self.packs.iter_mut();
        packs
            .find_map(|pack| match &mut pack.rows {
                PackRows::Files(rows) => Some(rows),
                _ => None,
            })
            .unwrap()
    }

    fn binding(&mut self) -> &mut BindingRow {
        let mut packs = self.packs.iter_mut();
        packs
            .find_map(|pack| match &mut pack.rows {
                PackRows::Bindings(rows) => rows.first_mut(),
                _ => None,
            })
            .unwrap()
    }

    fn observation(&mut self) -> &mut ObservationRow {
        let mut packs = self.packs.iter_mut();
        packs
            .find_map(|pack| match &mut pack.rows {
                PackRows::Observations(rows) => rows.first_mut(),
                _ => None,
            })
            .unwrap()
    }

    fn witness(&mut self) -> &mut WitnessRow {
        let mut packs = self.packs.iter_mut();
        packs
            .find_map(|pack| match &mut pack.rows {
                PackRows::Witnesses(rows) => rows.first_mut(),
                _ => None,
            })
            .unwrap()
    }
}

/// Changes what is sent, and says what is found of it.
type Break = fn(&mut Sent) -> Fault;

#[test]
fn a_snapshot_that_is_not_whole_is_refused_by_name_and_the_target_stays() {
    let table: [(&str, Break, Refusal); 16] = [
        (
            "a pack is left out",
            |sent| {
                sent.packs.retain(|pack| pack.kind() != PackKind::Bindings);
                Fault::Pack {
                    kind: PackKind::Bindings,
                    place: 0,
                }
            },
            Refusal::Incomplete,
        ),
        (
            "a pack is another one than was announced",
            |sent| {
                sent.binding().revision = revision('c');
                Fault::Packs {
                    kind: PackKind::Bindings,
                }
            },
            Refusal::Damaged,
        ),
        (
            "the facts of a file do not come",
            |sent| {
                sent.facts = 1;
                // They are asked for in the order of their digests.
                let mut files = sent.files().clone();
                files.sort_by_key(|file| file.facts);
                Fault::Facts {
                    path: files[1].path.clone(),
                    facts: files[1].facts,
                }
            },
            Refusal::Incomplete,
        ),
        (
            "the text of a file does not come",
            |sent| {
                sent.new.manifest.texts = true;
                sent.files().truncate(1);
                sent.announce();
                let file = &sent.files()[0];
                Fault::Text {
                    path: file.path.clone(),
                    content: file.content,
                }
            },
            Refusal::Incomplete,
        ),
        (
            "the second pack of files begins before the first ends",
            |sent| {
                let first = sent.files().remove(0);
                let rows = PackRows::Files(vec![first]);
                sent.packs.push(Pack { place: 1, rows });
                sent.announce();
                Fault::Order {
                    path: path("src/a.rs"),
                }
            },
            Refusal::Damaged,
        ),
        (
            "a file is said to be of another language than its facts",
            |sent| {
                sent.files()[0].language = Language::python();
                sent.announce();
                Fault::Rules {
                    path: path("src/a.rs"),
                }
            },
            Refusal::Damaged,
        ),
        (
            "a grammar is said to be another one than that of the facts",
            |sent| {
                sent.files().truncate(1);
                sent.announce();
                let grammars = &mut sent.new.manifest.inputs.grammars;
                grammars.insert(Language::rust(), GrammarVersion("2".into()));
                Fault::Rules {
                    path: path("src/a.rs"),
                }
            },
            Refusal::Damaged,
        ),
        (
            "a build covered a file that is not there so",
            |sent| {
                let other = CoveredEntry {
                    path: path("src/a.rs"),
                    facts: sent.checkout.digest("src/b.rs"),
                };
                sent.witness().files.push(other);
                sent.announce();
                Fault::Covered {
                    path: path("src/a.rs"),
                }
            },
            Refusal::Incomplete,
        ),
        (
            "a binding begins at no reference",
            |sent| {
                sent.binding().reference.local = LocalId(1);
                sent.announce();
                Fault::Reference {
                    end: end(&sent.checkout, "src/b.rs", 1),
                }
            },
            Refusal::Incomplete,
        ),
        (
            "a binding leads to no declaration",
            |sent| {
                let absent = end(&sent.checkout, "src/a.rs", 2);
                sent.binding().target = BindingTarget::Here(absent.clone());
                sent.announce();
                Fault::Declaration { end: absent }
            },
            Refusal::Incomplete,
        ),
        (
            "a binding leads into other facts of the file",
            |sent| {
                let mut absent = end(&sent.checkout, "src/a.rs", 0);
                absent.facts = Digest::of(b"others");
                sent.binding().target = BindingTarget::Here(absent.clone());
                sent.announce();
                Fault::Declaration { end: absent }
            },
            Refusal::Incomplete,
        ),
        (
            "a binding is of an artifact that nobody named",
            |sent| {
                sent.binding().source = build("2");
                sent.announce();
                Fault::Witness { source: build("2") }
            },
            Refusal::Damaged,
        ),
        (
            "a report saw what is not there",
            |sent| {
                sent.observation().target.local = LocalId(2);
                sent.announce();
                Fault::Declaration {
                    end: end(&sent.checkout, "src/a.rs", 2),
                }
            },
            Refusal::Incomplete,
        ),
        (
            "one report is of two revisions",
            |sent| {
                let mut other = sent.observation().clone();
                other.revision = revision('c');
                let report = other.report;
                let rows = PackRows::Observations(vec![other]);
                sent.packs.push(Pack { place: 1, rows });
                sent.announce();
                Fault::Report { report }
            },
            Refusal::Damaged,
        ),
        (
            "it does not rest on what it says",
            |sent| {
                let artifacts = &mut sent.new.manifest.inputs.artifacts;
                artifacts.insert(BuildId::parse("macos").unwrap(), Digest::of(b"3"));
                Fault::Inputs
            },
            Refusal::Damaged,
        ),
        (
            "a build has to cover each file and covers one",
            |sent| {
                let languages = &mut sent.new.requirements.languages;
                languages.insert(Language::rust(), CoverageLevel::Semantic);
                Fault::Coverage {
                    language: Language::rust(),
                    files: 1,
                }
            },
            Refusal::Coverage,
        ),
    ];
    let archive = Archive::new();
    archive.publish(&main_branch(), &Machine::at('b', &[("src/z.rs", "fn old")]));
    let before = archive.state(&main_branch());
    let replaces = before.as_ref().map(|state| state.pointer.clone());
    for (what, change, reason) in table {
        // Each has a shelf that knows none of its facts.
        let archive_of_facts = Archive::new();
        let archive = if what.contains("facts of a file") {
            &archive_of_facts
        } else {
            &archive
        };
        let before = archive.state(&main_branch());
        let machine = bound_to(0);
        let mut sent = Sent {
            new: machine.announce(main_branch(), replaces.clone()),
            packs: machine.promised(),
            facts: usize::MAX,
            checkout: Checkout::of(&FILES),
        };
        let fault = change(&mut sent);

        let id = archive.begin("alice", &sent.new);
        for pack in &sent.packs {
            archive.store.receive(&id, pack, Moment(0)).unwrap();
        }
        let mut asked = archive.missing(&id, AskedKind::Facts);
        asked.truncate(sent.facts);
        let facts = machine.kept.store.facts_for(&machine.key, &asked).unwrap();
        for pack in &facts {
            archive.store.receive(&id, pack, Moment(0)).unwrap();
        }

        // Whoever did not hear the answer asks once more.
        for time in ["first", "again"] {
            let checked = archive.store.check(&id, &Endless).unwrap();
            let Checked::Refused {
                reason: told,
                faults,
            } = checked
            else {
                panic!("{what}, {time}: {checked:?}")
            };
            assert_eq!(told, reason, "{what}, {time}");
            assert_eq!(faults.first, std::slice::from_ref(&fault), "{what}, {time}");
            assert_eq!(faults.count, 1, "{what}, {time}");
        }
        let published = archive.store.publish(&id, Moment(1));
        let ended = matches!(published, Err(ArchiveError::State(StateRefused::Ended)));
        assert!(ended, "{what}: {published:?}");
        assert_eq!(archive.state(&main_branch()), before, "{what}");
    }

    // As it is, it is published, with everything that was said of it.
    let whole = bound_to(0);
    archive.publish(&main_branch(), &whole);
    let state = archive.state(&main_branch()).unwrap();
    let rust = LanguageCoverage {
        syntax: 0,
        declared: 1,
        semantic: 1,
    };
    let coverage = &state.generations[0].coverage;
    assert_eq!(coverage.languages[&Language::rust()], rust);
}

#[test]
fn evidence_of_what_the_code_is_no_longer_keeps_no_snapshot_from_being_published() {
    let mut machine = bound_to(0);
    machine.checkout.write("src/a.rs", "fn send");
    let (store, reading) = (&machine.kept.store, Reading::default());
    let read = store.synchronise(&machine.key, None, &machine.checkout, &reading);
    read.unwrap();
    let archive = Archive::new();
    archive.publish(&main_branch(), &machine);
    assert_eq!(bound(&archive, &main_branch()), [0; 0]);
    // What the build said of the file that is as it was stays.
    let reader = archive.open(&archive.named(&main_branch())).unwrap();
    let coverage = reader.coverage().unwrap();
    assert_eq!(coverage.languages[&Language::rust()].semantic, 1);
}

/// Lets one step be done each time.
#[derive(Default)]
struct OneStep(Cell<bool>);

impl Budget for OneStep {
    fn stop(&self) -> Option<StopReason> {
        self.0.replace(true).then_some(StopReason::Time)
    }
}

#[test]
fn a_check_goes_on_where_its_time_ended() {
    let archive = Archive::new();
    let machine = bound_to(0);
    let id = archive.begin("alice", &machine.announce(main_branch(), None));
    archive.send(&id, &machine);
    let mut stopped = 0;
    loop {
        // Each time it is another process.
        match archive.again().check(&id, &OneStep::default()).unwrap() {
            Checked::Whole => break,
            Checked::Stopped(reason) => assert_eq!(reason, StopReason::Time),
            refused @ Checked::Refused { .. } => panic!("{refused:?}"),
        }
        let early = archive.store.publish(&id, Moment(1));
        let refused = matches!(early, Err(ArchiveError::State(StateRefused::NotChecked)));
        assert!(refused, "{early:?}");
        let late = archive
            .store
            .receive(&id, &machine.promised()[0], Moment(1));
        let refused = matches!(late, Err(ArchiveError::State(StateRefused::Checking)));
        assert!(refused, "{late:?}");
        stopped += 1;
        assert!(stopped < 50, "it comes to no end");
    }
    assert!(stopped > 2, "{stopped}");
    archive.store.publish(&id, Moment(1)).unwrap();
    let reader = archive.open(&archive.named(&main_branch())).unwrap();
    assert_eq!(places(&*reader, "send"), ["src/a.rs#send"]);
}

/// Lets somebody else go on with the check before each step.
struct Overtaken<'a> {
    archive: &'a Archive,
    id: &'a PublicationId,
    /// How far the other one goes each time.
    other: fn() -> Box<dyn Budget>,
}

impl Budget for Overtaken<'_> {
    fn stop(&self) -> Option<StopReason> {
        let other = (self.other)();
        self.archive.again().check(self.id, &*other).unwrap();
        None
    }
}

#[test]
fn two_who_check_one_publication_at_one_time_do_its_work_once() {
    let step_by_step: fn() -> Box<dyn Budget> = || Box::new(OneStep::default());
    let to_the_end: fn() -> Box<dyn Budget> = || Box::new(Endless);
    for other in [step_by_step, to_the_end] {
        let archive = Archive::new();
        let machine = bound_to(0);
        let id = archive.begin("alice", &machine.announce(main_branch(), None));
        archive.send(&id, &machine);
        let overtaken = Overtaken {
            archive: &archive,
            id: &id,
            other,
        };
        let checked = archive.store.check(&id, &overtaken).unwrap();
        assert_eq!(checked, Checked::Whole);
        archive.store.publish(&id, Moment(1)).unwrap();
        let reader = archive.open(&archive.named(&main_branch())).unwrap();
        let send = reader.declarations_named("send", 2).unwrap().rows[0].id();
        assert_eq!(reader.observations(send, 9).unwrap().len(), 1);
    }
}

/// The declaration that the call in `src/b.rs` is bound to on a target.
fn bound(archive: &Archive, target: &Target) -> Vec<u32> {
    let reader = archive.open(&archive.named(target)).unwrap();
    let call = reader.references_named("send", None, 1).unwrap().rows[0].id();
    let bindings = reader.bindings_from(call).unwrap().into_iter();
    bindings
        .map(|binding| match binding.target {
            BindingTarget::Here(target) => target.local.0,
            BindingTarget::Outside(target) => panic!("{target:?}"),
        })
        .collect()
}

#[test]
fn what_a_member_says_falsely_of_a_branch_is_no_ground_for_main() {
    let archive = Archive::new();
    let topic = branch("topic");
    // The member says of the content that `main` has at `src/a.rs` that it declares something else.
    let lying = Machine::at('a', &[("src/a.rs", "fn lie"), FILES[1]]);
    let mut new = lying.announce(topic.clone(), None);
    let mut packs = lying.promised();
    let mut files = Vec::new();
    for pack in &mut packs {
        if let PackRows::Files(rows) = &mut pack.rows {
            rows[0].content = Digest::of(FILES[0].1.as_bytes());
            files.clone_from(rows);
            let digest = Digest::of(pack.encode().unwrap().as_bytes());
            let summary = PackSummary::of([(digest, 2)]);
            new.manifest.packs.insert(PackKind::Files, summary);
        }
    }
    new.manifest.inputs.files = digest_of_rows(&files).unwrap();
    let id = archive.begin("bob", &new);
    for pack in &packs {
        archive.store.receive(&id, pack, Moment(0)).unwrap();
    }
    let asked = archive.missing(&id, AskedKind::Facts);
    for pack in lying.kept.store.facts_for(&lying.key, &asked).unwrap() {
        archive.store.receive(&id, &pack, Moment(0)).unwrap();
    }
    assert_eq!(archive.store.check(&id, &Endless).unwrap(), Checked::Whole);
    archive.store.publish(&id, Moment(0)).unwrap();

    let honest = bound_to(0);
    let id = archive.begin("alice", &honest.announce(main_branch(), None));
    let own = honest.checkout.digest("src/a.rs");
    assert_eq!(archive.send(&id, &honest), [own], "its publisher is asked");
    assert_eq!(archive.store.check(&id, &Endless).unwrap(), Checked::Whole);
    archive.store.publish(&id, Moment(0)).unwrap();
    let reader = archive.open(&archive.named(&main_branch())).unwrap();
    assert_eq!(places(&*reader, "send"), ["src/a.rs#send"]);
    assert_eq!(places(&*reader, "lie"), [""; 0]);
    let of_topic = archive.open(&archive.named(&topic)).unwrap();
    assert_eq!(places(&*of_topic, "lie"), ["src/a.rs#lie"]);

    // The same files, the same artifact, and another word of what the artifact says.
    let member = branch("other");
    archive.publish(&member, &bound_to(1));
    archive.publish(&main_branch(), &honest);
    assert_eq!(bound(&archive, &member), [1]);
    assert_eq!(bound(&archive, &main_branch()), [0]);
    // That word alone makes it another snapshot.
    assert!(!archive.publish(&member, &honest).was_there);
    assert_eq!(bound(&archive, &member), [0]);
}
