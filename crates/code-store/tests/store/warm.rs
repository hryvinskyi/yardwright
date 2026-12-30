//! A store that kept its resolutions over many edits answers as one that was built just now.

mod edits;
mod resolver;

use std::collections::BTreeMap;

use yw_code_model::evidence::Confidence;
use yw_code_model::facts::LocalId;
use yw_code_model::names::RelativePath;
use yw_code_model::reader::{GraphReader, ReferenceId, Resolution, ResolvedTarget};
use yw_code_model::snapshot::ResolverVersion;
use yw_code_store::{Reanalysis, Reason, Store};

use crate::support::{Checkout, Kept, Reading, only, path, working};
use edits::World;
use resolver::{Answer, Resolver};

/// The answers of all references, in the order of their files.
struct Answers {
    told: Vec<(RelativePath, u32, Answer)>,
    /// How many of them were kept from an earlier view, by the question they answer.
    kept: BTreeMap<&'static str, usize>,
}

/// Resolves every reference of the view, and keeps what had to be worked out.
fn resolve_all(store: &Store) -> Answers {
    let reader = store.reader(&working()).unwrap();
    let resolver = Resolver::new(&reader);
    let mut answers = Answers {
        told: Vec::new(),
        kept: BTreeMap::new(),
    };
    for row in reader.files(None, usize::MAX).unwrap().rows {
        let facts = reader.facts(row.file.id).unwrap().unwrap();
        for reference in &facts.references {
            let id = ReferenceId {
                file: row.file.id,
                local: LocalId(reference.id.0),
            };
            let kept = reader.resolved(id).unwrap();
            if kept.is_some() {
                *answers
                    .kept
                    .entry(resolver::question(reference))
                    .or_default() += 1;
            }
            let resolution = kept.unwrap_or_else(|| {
                let made = resolver.resolve(id, reference);
                reader.keep(&made).unwrap();
                made
            });
            let answer = resolver.answer(&resolution);
            answers
                .told
                .push((row.file.path.clone(), reference.id.0, answer));
        }
    }
    reader.finish().unwrap();
    answers
}

fn build(store: &Store, world: &World) {
    store
        .synchronise(&working(), None, &world.checkout, &Reading::default())
        .unwrap();
}

fn bind(store: &Store, world: &World) {
    let (source, covered, pairs) = &world.bindings;
    store
        .replace_bindings(&working(), source, &world.revision(), covered, pairs)
        .unwrap();
}

/// The same input in a store that knows nothing yet.
fn built_now(world: &World) -> (Answers, yw_code_model::digest::Digest) {
    let store = Store::in_memory().unwrap();
    build(&store, world);
    bind(&store, world);
    let snapshot = store.status(&working()).unwrap().unwrap().version.snapshot;
    (resolve_all(&store), snapshot)
}

/// Makes the edits of one seed, and gives how many answers were kept over them, by their question.
fn follow(seed: u64) -> BTreeMap<&'static str, usize> {
    let mut kept = BTreeMap::new();
    let warm = Kept::new();
    let mut world = World::new(seed);
    build(&warm.store, &world);
    bind(&warm.store, &world);
    resolve_all(&warm.store);
    let mut story = Vec::new();
    for step in 0..60 {
        let edit = world.edit();
        story.push(edit);
        build(&warm.store, &world);
        if world.bound_anew {
            bind(&warm.store, &world);
        }
        let now = resolve_all(&warm.store);
        let (cold, snapshot) = built_now(&world);
        for (now, cold) in now.told.iter().zip(&cold.told) {
            assert_eq!(now, cold, "seed {seed}, step {step}: {story:#?}");
        }
        assert_eq!(now.told.len(), cold.told.len());
        let status = warm.store.status(&working()).unwrap().unwrap();
        assert_eq!(
            status.version.snapshot, snapshot,
            "seed {seed}, step {step}"
        );
        for (question, count) in now.kept {
            *kept.entry(question).or_default() += count;
        }
    }
    kept
}

#[test]
fn what_is_kept_over_an_edit_is_what_a_new_store_would_say() {
    let mut kept = BTreeMap::<&str, usize>::new();
    std::thread::scope(|scope| {
        let seeds = [1, 2, 3, 4].map(|seed| scope.spawn(move || follow(seed)));
        for (question, count) in seeds.into_iter().flat_map(|seed| seed.join().unwrap()) {
            *kept.entry(question).or_default() += count;
        }
    });
    // Were everything dropped at each edit, nothing would be proven.
    for question in resolver::QUESTIONS {
        assert!(
            kept.get(question).is_some_and(|count| *count > 40),
            "{kept:?}"
        );
    }
}

#[test]
fn resolutions_of_other_rules_are_dropped_and_the_report_says_so() {
    let kept = Kept::new();
    let checkout = Checkout::of(&[
        ("src/a.rs", "fn send"),
        ("src/b.rs", "call send\ncall send"),
        ("src/c.rs", "call send"),
    ]);
    let synchronise = || {
        kept.store
            .synchronise(&working(), None, &checkout, &Reading::default())
            .unwrap()
    };
    synchronise();
    let count = |answers: Answers| answers.kept.values().sum::<usize>();
    assert_eq!(count(resolve_all(&kept.store)), 0);
    assert_eq!(count(resolve_all(&kept.store)), 3);
    let older = ResolverVersion::CURRENT.0 - 1;
    kept.database()
        .execute("UPDATE views SET resolver = ?1", [older])
        .unwrap();

    assert_eq!(
        count(resolve_all(&kept.store)),
        0,
        "what other rules made is not an answer, even before the view is synchronised"
    );
    let report = synchronise();
    assert_eq!(
        report.reanalysed,
        [Reanalysis {
            reason: Reason::Resolver,
            files: 2
        }]
    );
    assert_eq!(count(resolve_all(&kept.store)), 0);
    assert_eq!(count(resolve_all(&kept.store)), 3);
}

#[test]
fn a_change_of_packages_alone_drops_what_rests_on_them_and_nothing_else() {
    let kept = Kept::new();
    let mut world = World::new(1);
    world.checkout = Checkout::of(&[
        ("src/a.rs", "fn send\nask packages\ncall send"),
        ("src/b.rs", "call send"),
    ]);
    build(&kept.store, &world);
    resolve_all(&kept.store);
    world.change_packages();

    let report = kept
        .store
        .synchronise(&working(), None, &world.checkout, &Reading::default())
        .unwrap();

    assert_eq!(
        report.reanalysed,
        [Reanalysis {
            reason: Reason::Packages,
            files: 1
        }]
    );
    let left: Vec<_> = resolve_all(&kept.store).kept.into_iter().collect();
    assert_eq!(left, [("name", 2)]);
    assert_eq!(world.checkout.files.len(), 2);
    assert!(world.checkout.files.contains_key(path("src/b.rs").as_str()));
}

#[test]
fn a_resolution_goes_with_the_file_it_leads_to_whatever_it_says_it_used() {
    let kept = Kept::new();
    let mut world = World::new(1);
    world.checkout = Checkout::of(&[
        ("src/a.rs", "fn send"),
        ("src/b.rs", "call send"),
        ("src/c.rs", "fn open"),
    ]);
    build(&kept.store, &world);
    let reader = kept.store.reader(&working()).unwrap();
    let reference = reader.references_named("send", None, 1).unwrap().rows[0].id();
    let target = ResolvedTarget {
        symbol: only(&reader, "send"),
        confidence: Confidence::Proven,
        evidence: Vec::new(),
    };
    let silent = Resolution {
        reference,
        targets: vec![target],
        outside: Vec::new(),
        gaps: Vec::new(),
        used: [].into(),
    };
    reader.keep(&silent).unwrap();
    assert_eq!(reader.finish().unwrap(), 1);

    let mut resolved_after = |file: &str, text: &str| {
        world.checkout.write(file, text);
        build(&kept.store, &world);
        let reader = kept.store.reader(&working()).unwrap();
        reader.resolved(reference).unwrap()
    };
    assert_eq!(resolved_after("src/c.rs", "fn draw"), Some(silent));
    assert_eq!(resolved_after("src/a.rs", "fn open\nfn send"), None);
}

#[test]
fn files_keep_their_order_however_many_come_between_two_others() {
    let kept = Kept::new();
    let mut world = World::new(1);
    world.checkout = Checkout::of(&[
        ("src/a.rs", "fn send"),
        ("src/z.rs", "call send\nask bindings"),
    ]);
    world.bindings.2 = Vec::new();
    // Each new file stands right behind the first one, until there is no id left between two. It asks for
    // something else than the last file does, so that an answer under the id of another file shows.
    for letter in ('b'..'z').rev() {
        build(&kept.store, &world);
        let warm = resolve_all(&kept.store);
        assert!(warm.told == built_now(&world).0.told, "before {letter}");
        world
            .checkout
            .write(&format!("src/{letter}.rs"), "fn open\ncall open");
    }
}
