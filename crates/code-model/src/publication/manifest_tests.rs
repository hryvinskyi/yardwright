use std::collections::{BTreeMap, BTreeSet};

use super::{
    AnnouncementRefused, Fault, MOST_FILES, MOST_LISTED_PACKS, MOST_PACKS, Manifest,
    NewPublication, PackKind, PackSummary, Pointer, Requirements, Target,
};
use crate::digest::Digest;
use crate::facts::{FactsVersion, GrammarVersion};
use crate::names::{Language, RepositoryId};
use crate::snapshot::{ResolverVersion, Revision, SelectionVersion, Shelf, SnapshotInputs};

fn summary(packs: u32, rows: u64) -> PackSummary {
    PackSummary {
        packs,
        rows,
        digest: Digest::of(b"packs"),
    }
}

fn announced() -> NewPublication {
    NewPublication {
        target: Target::Branch("main".into()),
        base: None,
        replaces: None,
        out_of_order: false,
        requirements: Requirements::default(),
        manifest: Manifest {
            inputs: SnapshotInputs {
                repository: RepositoryId::made_up(),
                revision: Revision::zero(),
                build: None,
                selection: SelectionVersion(1),
                facts: FactsVersion::CURRENT,
                grammars: BTreeMap::new(),
                artifacts: BTreeMap::new(),
                adapters: BTreeMap::new(),
                resolver: ResolverVersion::CURRENT,
                files: Digest::of(b"files"),
                packages: Digest::of(b"packages"),
                interfaces: Digest::of(b"interfaces"),
                evidence: Digest::of(b"evidence"),
            },
            packs: BTreeMap::from([(PackKind::Files, summary(1, 1))]),
            unread: 0,
            built_at: Some("2026-01-02T03:04:05Z".into()),
            texts: false,
        },
    }
}

fn shelf() -> Shelf {
    Shelf {
        project: "one".into(),
        repository: RepositoryId::made_up(),
    }
}

#[test]
fn an_announcement_that_could_not_be_kept_is_refused_before_anything_is_sent() {
    type Edit = fn(&mut NewPublication);
    let table: [(&str, Edit, Option<AnnouncementRefused>); 14] = [
        ("as it is", |_| {}, None),
        (
            "the most files",
            |it| {
                it.manifest.packs = [(PackKind::Files, summary(9, MOST_FILES))].into();
            },
            None,
        ),
        (
            "one file more",
            |it| {
                it.manifest.packs = [(PackKind::Files, summary(9, MOST_FILES + 1))].into();
            },
            Some(AnnouncementRefused::Files(MOST_FILES + 1)),
        ),
        (
            "too many packs in all",
            |it| {
                it.manifest.packs = [
                    (PackKind::Files, summary(1, 1)),
                    (PackKind::Gaps, summary(MOST_PACKS, 1)),
                ]
                .into();
            },
            Some(AnnouncementRefused::Packs(u64::from(MOST_PACKS) + 1)),
        ),
        (
            "a long list that a reader has in memory",
            |it| {
                it.manifest.packs =
                    [(PackKind::Interfaces, summary(MOST_LISTED_PACKS + 1, 1))].into();
            },
            Some(AnnouncementRefused::Listed(PackKind::Interfaces)),
        ),
        (
            "facts, which are asked for",
            |it| {
                it.manifest.packs = [(PackKind::Facts, summary(1, 1))].into();
            },
            Some(AnnouncementRefused::AskedFor(PackKind::Facts)),
        ),
        (
            "another repository",
            |it| it.manifest.inputs.repository = RepositoryId::parse("gadgets").unwrap(),
            Some(AnnouncementRefused::Repository),
        ),
        (
            "facts of other rules",
            |it| it.manifest.inputs.facts = FactsVersion(FactsVersion::CURRENT.0 + 1),
            Some(AnnouncementRefused::FactsVersion(FactsVersion(
                FactsVersion::CURRENT.0 + 1,
            ))),
        ),
        (
            "more unread files than are counted",
            |it| it.manifest.unread = u64::MAX,
            Some(AnnouncementRefused::Unread),
        ),
        (
            "a time that is none",
            |it| it.manifest.built_at = Some("<yesterday>".into()),
            Some(AnnouncementRefused::BuiltAt),
        ),
        (
            "a branch without a name",
            |it| it.target = Target::BaseOf(String::new()),
            Some(AnnouncementRefused::Target),
        ),
        (
            "a branch with a line end",
            |it| it.target = Target::Branch("a\nb".into()),
            Some(AnnouncementRefused::Target),
        ),
        (
            "a branch with a long name",
            |it| it.target = Target::Branch("a".repeat(1025)),
            Some(AnnouncementRefused::Target),
        ),
        (
            "a long list of what it rests on",
            |it| {
                let version = GrammarVersion("1".repeat(64 * 1024));
                it.manifest.inputs.grammars = [(Language::rust(), version)].into();
            },
            Some(AnnouncementRefused::TooLong),
        ),
    ];
    for (what, edit, refused) in table {
        let mut announced = announced();
        edit(&mut announced);
        assert_eq!(announced.check(&shelf()).err(), refused, "{what}");
    }
}

/// What changes in an announcement, whether it is another publication then, and whether the snapshot
/// is another one.
type Row = (&'static str, fn(&mut NewPublication), bool, bool);

#[test]
fn a_publication_and_its_snapshot_are_known_again_by_everything_but_the_time_they_were_built() {
    let table: [Row; 9] = [
        (
            "built at another time",
            |it| it.manifest.built_at = None,
            false,
            false,
        ),
        (
            "another target",
            |it| it.target = Target::BaseOf("main".into()),
            true,
            false,
        ),
        (
            "another pointer",
            |it| {
                it.replaces = Some(Pointer {
                    generation: 1,
                    moved: 1,
                    revision: Revision::zero(),
                });
            },
            true,
            false,
        ),
        (
            "other inputs",
            |it| it.manifest.inputs.files = Digest::of(b"other"),
            true,
            true,
        ),
        // The identity of the inputs says nothing of these.
        (
            "other bindings",
            |it| {
                it.manifest.packs.insert(PackKind::Bindings, summary(1, 1));
            },
            true,
            true,
        ),
        (
            "as many observations",
            |it| {
                it.manifest
                    .packs
                    .insert(PackKind::Observations, summary(1, 1));
            },
            true,
            true,
        ),
        (
            "a pack of others",
            |it| {
                let mut other = summary(1, 1);
                other.digest = Digest::of(b"others");
                it.manifest.packs.insert(PackKind::Bindings, other);
            },
            true,
            true,
        ),
        ("more unread files", |it| it.manifest.unread = 1, true, true),
        ("with texts", |it| it.manifest.texts = true, true, true),
    ];
    let before = announced();
    let mut seen = vec![before.manifest.digest()];
    for (what, edit, publication, snapshot) in table {
        let mut after = announced();
        edit(&mut after);
        let same = after.content().unwrap() == before.content().unwrap();
        assert_eq!(same, !publication, "{what}");
        let digest = after.manifest.digest();
        assert_eq!(!seen.contains(&digest), snapshot, "{what}");
        seen.push(digest);
    }
}

#[test]
fn one_snapshot_has_another_name_as_each_generation_of_each_target() {
    let manifest = announced().manifest;
    let (main, topic) = (|| "main".to_owned(), || "topic".to_owned());
    let names = [
        (Target::Branch(main()), 1),
        (Target::Branch(main()), 2),
        (Target::Branch(topic()), 1),
        (Target::BaseOf(main()), 1),
    ]
    .map(|(target, number)| manifest.generation(&target, number));
    assert_eq!(BTreeSet::from(names).len(), names.len());
}

#[test]
fn every_pack_that_did_not_come_is_named_and_so_is_a_list_of_others() {
    let packs = |digits: &[u8]| -> BTreeMap<u32, (Digest, u64)> {
        let packs = digits.iter().map(|digit| (Digest::of(&[*digit]), 1));
        (0..).zip(packs).collect()
    };
    let mut manifest = announced().manifest;
    manifest.packs = [
        (PackKind::Files, packs(b"ab")),
        (PackKind::Gaps, packs(b"c")),
    ]
    .map(|(kind, packs)| (kind, PackSummary::of(packs.into_values())))
    .into();
    let compare = |files: BTreeMap<_, _>, gaps: &[u8]| {
        let arrived = [(PackKind::Files, files), (PackKind::Gaps, packs(gaps))].into();
        manifest.compare(&arrived).first
    };
    let pack = |kind, place| Fault::Pack { kind, place };
    let second = packs(b"ab").split_off(&1);

    assert_eq!(compare(packs(b"ab"), b"c"), []);
    let missing = [pack(PackKind::Files, 0), pack(PackKind::Gaps, 0)];
    assert_eq!(compare(second, b""), missing);
    let kind = PackKind::Files;
    assert_eq!(compare(packs(b"ba"), b"c"), [Fault::Packs { kind }]);
}
