//! A store that kept its resolutions over many edits answers as one that was built just now.

mod edits;
mod resolver;

use std::collections::BTreeMap;

use yw_code_model::adapter::AdapterProgram;
use yw_code_model::digest::Digest;
use yw_code_model::evidence::Confidence;
use yw_code_model::facts::LocalId;
use yw_code_model::names::{AdapterId, Ecosystem, RelativePath};
use yw_code_model::publication::FactsEnd;
use yw_code_model::reader::{
    BindingSource, BindingTarget, GraphReader, OutsideTarget, ReferenceId, Resolution,
    ResolvedTarget,
};
use yw_code_model::snapshot::ResolverVersion;
use yw_code_store::{BoundPair, Reanalysis, Reason, Store};

use crate::support::{Checkout, Kept, Reading, only, path, revision, working};
use edits::World;
use resolver::{Answer, Resolver};

/// The answers of all references, in the order of their files.
struct Answers {
    told: Vec<(RelativePath, u32, Answer)>,
    /// How many of them were kept from an earlier view, by the question they answer.
    kept: BTreeMap<&'static str, usize>,
    /// What a search finds, the best match first, each with its weight.
    found: Vec<(RelativePath, String, f64)>,
}

/// Resolves every reference of the view, and keeps what had to be worked out.
fn resolve_all(store: &Store) -> Answers {
    let reader = store.reader(&working()).unwrap();
    let resolver = Resolver::new(&reader);
    let mut answers = Answers {
        told: Vec::new(),
        kept: BTreeMap::new(),
        found: Vec::new(),
    };
    let words = ["send", "open", "store", "method"].map(str::to_owned);
    for (row, weight) in reader.search(&words, usize::MAX).unwrap() {
        let path = row.file.path.clone();
        answers.found.push((path, row.qualified, weight));
    }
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
    for (name, word) in &world.words {
        let source = edits::build(name, word.artifact);
        store
            .replace_bindings(
                &working(),
                &source,
                &word.revision,
                &word.covered,
                &word.pairs,
            )
            .unwrap();
    }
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
        assert_eq!(
            now.found, cold.found,
            "seed {seed}, step {step}: {story:#?}"
        );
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
fn an_artifact_drops_the_answers_of_those_files_alone_whose_pairs_it_changes() {
    let kept = Kept::new();
    let mut checkout = Checkout::of(&[
        ("src/a.rs", "fn send\nfn carry"),
        ("src/b.rs", "ask bindings"),
        ("src/c.rs", "ask bindings"),
        ("src/d.rs", "fn draw"),
    ]);
    let store = &kept.store;
    let synchronise = |checkout: &Checkout| {
        store
            .synchronise(&working(), None, checkout, &Reading::default())
            .unwrap();
    };
    synchronise(&checkout);
    let end = |file: &str, local: u32| FactsEnd {
        path: path(file),
        facts: checkout.digest(file),
        local: LocalId(local),
    };
    let pair = |file: &str, target: BindingTarget<FactsEnd>| BoundPair {
        reference: end(file, 0),
        target,
    };
    let here = |file: &str, local: u32| BindingTarget::Here(end(file, local));
    let outside = |version: &str| {
        BindingTarget::Outside(OutsideTarget {
            ecosystem: Ecosystem::cargo(),
            package: "mail".into(),
            module: None,
            name: "push".into(),
            versions: vec![version.into()],
        })
    };
    // The files whose answers are still served, each of which is the one that would be made now.
    let served = || {
        let reader = store.reader(&working()).unwrap();
        let resolver = Resolver::new(&reader);
        let mut served = Vec::new();
        for row in reader.references_named("bindings", None, 9).unwrap().rows {
            let now = resolver.resolve(row.id(), &row.reference);
            match reader.resolved(row.id()).unwrap() {
                Some(kept) => {
                    assert_eq!(kept, now, "{}", row.file.path);
                    served.push(row.file.path.to_string());
                }
                None => reader.keep(&now).unwrap(),
            }
        }
        reader.finish().unwrap();
        served
    };
    let (b, c) = ("src/b.rs", "src/c.rs");
    let linux = |artifact| edits::build("linux", artifact);
    let macos = |artifact| edits::build("macos", artifact);
    let program = |version: &str| BindingSource::Adapter {
        program: AdapterProgram::new(
            AdapterId::parse("analyser").unwrap(),
            version,
            Digest::of(b"program"),
        )
        .unwrap(),
        local: false,
    };
    let bind = |source: BindingSource, digit: char, pairs: &[BoundPair]| {
        store
            .replace_bindings(&working(), &source, &revision(digit), &[], pairs)
            .unwrap();
    };
    let to_c = pair(c, here("src/d.rs", 0));
    let first = [pair(b, here("src/a.rs", 0)), to_c.clone()];
    bind(linux(1), 'a', &first);
    assert_eq!(served(), [""; 0]);
    assert_eq!(served(), [b, c]);
    let send = || Some(here("src/a.rs", 0));
    let carry = Some(here("src/a.rs", 1));
    let push = |version: &str| Some(outside(version));
    for (what, source, digit, of_b, left) in [
        ("the same", linux(2), 'b', send(), &[b, c][..]),
        ("another target", linux(3), 'b', carry, &[c]),
        ("one outside", linux(4), 'b', push("1.0.0"), &[c]),
        ("the same outside", linux(5), 'a', push("1.0.0"), &[b, c]),
        ("its version", linux(6), 'a', push("2.0.0"), &[c]),
        ("a pair less", linux(7), 'a', None, &[c]),
        ("a pair more", linux(8), 'a', send(), &[c]),
        ("a second build", macos(9), 'a', send(), &[]),
        // Two builds with one index are one witness, and with an index each they are two.
        ("one index", macos(8), 'a', send(), &[]),
        ("two again", macos(10), 'a', send(), &[]),
        ("a program outside", program("1"), 'a', send(), &[]),
        ("its next version", program("2"), 'b', send(), &[b, c]),
    ] {
        let of_b = of_b.map(|target| pair(b, target));
        let pairs: Vec<_> = of_b.into_iter().chain([to_c.clone()]).collect();
        bind(source, digit, &pairs);
        assert_eq!(served(), left, "{what}");
        assert_eq!(served(), [b, c], "{what}");
    }

    // Nothing but the word of the builds leads from one file to the other here.
    checkout.write("src/a.rs", "fn send\nfn carry\nfn fetch");
    synchronise(&checkout);
    assert_eq!(
        served(),
        [c],
        "what the pair of the other file leads to is gone"
    );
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
