//! Which files a change of a package or of its manifest reaches.

use yw_code_model::evidence::Evidence;
use yw_code_model::facts::{DeclarationKind, ReferenceRole, Target};
use yw_code_model::fakes::FactsBuilder;
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::names::{Ecosystem, RepositoryId};
use yw_code_model::packages::Package;
use yw_code_model::reader::GraphReader;

use super::programs::{consumers, wide, with_reader};
use super::support::{
    Endless, Graph, Repository, a_dependency, a_package, a_root, absolute, directory, imported,
    path, under,
};
use crate::{Delta, Engine, Scope, Visible, impact};

/// A package at a directory that needs `mail`.
fn needing(name: &str, needs: Option<(&str, &str)>) -> Package {
    let mut package = a_package(name, Ecosystem::cargo(), name);
    package.roots = vec![a_root(&format!("{name}/src"), "")];
    package
        .dependencies
        .extend(needs.map(|(requirement, locked)| {
            let mut mail = a_dependency("mail", &[]);
            mail.manifest = package.manifest.clone();
            mail.requirement = Some(requirement.to_owned());
            mail.locked = vec![locked.to_owned()];
            mail
        }));
    package
}

/// Two packages with a file each that imports `mail::Letter`, and one with a file that does not.
fn world(shop: Package, more: &[&str]) -> Graph {
    let importing = |at: &'static str, module: &'static str| {
        move |all: Repository| {
            all.file(at, module, "use", |file| {
                file.import("use", None, imported(absolute("mail"), "Letter"));
            })
        }
    };
    let all = importing("shop/src/a.rs", "shop::src::a")(Repository::default());
    let all = importing("stock/src/b.rs", "stock::src::b")(all);
    let all = all.file("shop/src/idle.rs", "shop::src::idle", "", |_| {});
    let all = more.iter().fold(all, |all, module| {
        let at = format!("{}.rs", module.replace("::", "/"));
        all.file(&at, module, "", |_| {})
    });
    all.package(shop)
        .package(needing("stock", Some(("^1", "1.0"))))
        .graph()
}

type Versions = Option<Vec<String>>;

/// The versions of each package that is needed otherwise, and who is told of it.
fn told<R: GraphReader>(before: &R, after: &R) -> (Vec<(Versions, Versions)>, Vec<String>) {
    let delta = Delta::between(before, after).unwrap();
    let (old, new) = (Engine::new(before, &Endless), Engine::new(after, &Endless));
    let answer = impact(&old, &new, &delta, &wide(), None).unwrap();
    let changes = answer.result.changes.iter();
    let versions = changes.filter_map(|change| {
        let needed = change.dependency.as_ref()?;
        Some((needed.before.clone(), needed.after.clone()))
    });
    (versions.collect(), consumers(&answer.result))
}

fn version(text: &str) -> Versions {
    Some(vec![text.to_owned()])
}

const READER: &str = "shop/src/a#<file> depends on shop/manifest#mail";

#[test]
fn a_package_that_is_needed_otherwise_reaches_the_files_of_that_manifest_that_import_it() {
    let base = world(needing("shop", Some(("^1", "1.0"))), &[]);
    // The lock file can hold the same version when the manifest admits others.
    let widened = world(needing("shop", Some((">=1", "1.0"))), &[]);
    assert_eq!(
        told(&base.reader, &widened.reader),
        (
            vec![(version("^1"), version(">=1"))],
            vec![format!("before 1 {READER}")]
        )
    );
    // The import is still there, and leads nowhere now.
    let without = world(needing("shop", None), &[]);
    assert_eq!(
        told(&base.reader, &without.reader),
        (
            vec![(version("1.0"), None)],
            vec![format!("broken before 1 {READER}")]
        )
    );
    // A module of the package itself stands before another package of that name.
    let own = |locked| world(needing("shop", Some(("^1", locked))), &["shop::src::mail"]);
    let (changed, reached) = told(&own("1.0").reader, &own("1.1").reader);
    assert_eq!((changed.len(), reached), (1, Vec::new()));
}

#[test]
fn a_package_is_not_surely_gone_where_its_manifest_was_not_read() {
    let before = world(needing("shop", Some(("^1", "1.0"))), &[]);
    let unread = Gap {
        path: Some(path("shop/manifest")),
        ..Gap::new(GapReason::GrammarError)
    };
    let after = with_reader(world(needing("shop", None), &[]), |reader| {
        reader.with_gaps(vec![unread.clone()])
    });
    let delta = Delta::between(&before.reader, &after.reader).unwrap();
    let answer = impact(&before.engine(), &after.engine(), &delta, &wide(), None).unwrap();
    let detail = answer.result.changes[0].detail.as_deref();
    assert_eq!(
        detail,
        Some("it is not known whether the manifest still names it")
    );
    assert_eq!(consumers(&answer.result), [format!("before 1 {READER}")]);
    assert_eq!(answer.gaps(), [unread]);
}

#[test]
fn a_name_for_a_whole_package_and_for_the_one_thing_in_it_is_told_once() {
    let locked = |version: &str| {
        Repository::default()
            .file("shop/src/a.rs", "shop::src::a", "use", |file| {
                let whole = imported(absolute(""), "mail");
                file.import("use", Some("e"), whole).everything = true;
                let one = imported(absolute("mail"), "default");
                file.import("use", Some("e"), one);
            })
            .package(needing("shop", Some(("^1", version))))
            .graph()
    };
    let (_, reached) = told(&locked("1.0").reader, &locked("1.1").reader);
    assert_eq!(reached, [format!("before 1 {READER}")]);
}

#[test]
fn an_import_of_a_package_that_two_tables_need_is_told_once_with_what_both_say() {
    let needed_twice = |locked: &str| {
        let mut shop = needing("shop", Some(("^1", locked)));
        let mut second = shop.dependencies[0].clone();
        second.development = true;
        second.requirement = Some("^2".to_owned());
        second.locked.push("2.0".to_owned());
        shop.dependencies.push(second);
        world(shop, &[])
    };
    let (before, after) = (needed_twice("1.0"), needed_twice("1.1"));
    let delta = Delta::between(&before.reader, &after.reader).unwrap();
    let answer = impact(&before.engine(), &after.engine(), &delta, &wide(), None).unwrap();
    assert_eq!(consumers(&answer.result), [format!("before 1 {READER}")]);
    let expected = Evidence::Manifest {
        path: path("shop/manifest"),
        package: "mail".to_owned(),
        required: Some("^1, ^2".to_owned()),
        locked: vec!["1.0".to_owned(), "2.0".to_owned()],
        provided: None,
    };
    assert_eq!(answer.result.consumers[0].link.evidence(), [expected]);
}

#[test]
fn a_manifest_that_counts_modules_from_elsewhere_reaches_the_files_whose_names_it_moves() {
    let rooted = |root: &str| {
        let mut shop = needing("shop", None);
        shop.roots = vec![a_root(root, "")];
        world(shop, &["shop::old::mail", "shop::new::mail"])
    };
    let (before, after) = (rooted("shop/old"), rooted("shop/new"));
    assert_eq!(
        told(&before.reader, &after.reader).1,
        ["before 1 shop/src/a#<file> depends on shop/manifest#shop"]
    );
}

/// The package `stock`, which takes packages from their directories in the repository, each under a
/// name that its manifest gives.
fn stock_with(local: &[(&str, &str)]) -> Package {
    let mut stock = a_package("stock", Ecosystem::cargo(), "stock");
    let needed = local.iter().map(|(at, name)| {
        let mut needed = a_dependency(at, &[name]);
        needed.manifest = stock.manifest.clone();
        needed.local = Some(directory(at));
        needed
    });
    stock.dependencies = needed.collect();
    stock
}

/// The package `shop`, whose code begins at this directory.
fn shop_at(root: &str) -> Package {
    let mut shop = a_package("shop", Ecosystem::cargo(), "shop");
    shop.roots = vec![a_root(root, "shop")];
    shop
}

/// `stock` with a file that imports `shop::mail::Letter`, and two directories with a module `mail`
/// for `shop`, which has no manifest when it is none.
fn built_from_shop(stock: Package, shop: Option<Package>) -> Graph {
    naming_a_letter(stock, shop, |file| {
        file.import("use", None, imported(absolute("shop::mail"), "Letter"));
    })
}

/// The same with a file that names the letter in this way, and with any packages beside `stock`.
fn naming_a_letter(
    stock: Package,
    others: impl IntoIterator<Item = Package>,
    state: impl FnOnce(&mut FactsBuilder),
) -> Graph {
    let all = ["old", "new"]
        .into_iter()
        .fold(Repository::default(), |all, own| {
            let at = format!("shop/{own}/mail.rs");
            all.file(&at, &format!("shop::{own}::mail"), "", |_| {})
        })
        .file("stock/src/b.rs", "stock::src::b", "use; Letter", state)
        .package(stock);
    others.into_iter().fold(all, Repository::package).graph()
}

#[test]
fn of_two_manifests_that_changed_the_one_is_told_that_leads_a_name_elsewhere() {
    let used = |stock: [Package; 2], shop: Package| {
        let [before, after] = stock;
        let before = built_from_shop(before, Some(shop_at("shop/old")));
        told(&before.reader, &built_from_shop(after, Some(shop)).reader).1
    };
    let mut with_a_feature = shop_at("shop/old");
    with_a_feature.features = [("fast".to_owned(), Vec::new())].into();
    let stock = || stock_with(&[("shop", "shop")]);
    // By its own manifest the name means another directory, whatever package is called so.
    let mut with_a_root = stock();
    let mut root = a_root("shop/new", "shop");
    root.reach.own_only = true;
    with_a_root.roots = vec![root];
    let link = "before 1 stock/src/b#<file> depends on";
    assert_eq!(
        [
            used(
                [stock(), stock_with(&[("shop", "shop"), ("pen", "pen")])],
                shop_at("shop/gone")
            ),
            used(
                [stock(), stock_with(&[("shop", "store")])],
                with_a_feature.clone()
            ),
            used([with_a_root, stock()], with_a_feature),
        ],
        [
            [format!("broken {link} shop/manifest#shop")],
            [format!("broken {link} stock/manifest#stock")],
            [format!("{link} stock/manifest#stock")],
        ]
    );
}

#[test]
fn a_name_that_its_own_manifest_leads_elsewhere_is_told_once_and_not_of_a_package_that_was_renamed()
{
    fn used(file: &mut FactsBuilder) {
        let letter = Target::Path(imported(absolute("shop::mail"), "Letter"));
        file.refer(ReferenceRole::Type, "Letter", "Letter", letter);
    }
    fn imported_and_used(file: &mut FactsBuilder) {
        file.import("use", None, imported(absolute("shop::mail"), "Letter"));
        used(file);
    }
    // `stock` takes a package from a directory, under a name of its own.
    let stock = |package: &str, at: &str, name: &str| {
        let mut stock = stock_with(&[(at, name)]);
        package.clone_into(&mut stock.dependencies[0].name);
        stock
    };
    let pen = || {
        let mut pen = a_package("pen", Ecosystem::cargo(), "pen");
        pen.roots = vec![a_root("pen/src", "pen")];
        pen
    };
    let mut store = shop_at("shop/old");
    store.name = "store".to_owned();
    store.roots = vec![a_root("shop/old", "store")];
    let renamed = || store.clone();
    let as_it_was = || shop_at("shop/old");
    let told = |stock_now: Package, shop: Package, state: fn(&mut FactsBuilder)| {
        let before = naming_a_letter(stock("shop", "shop", "shop"), [as_it_was(), pen()], state);
        let after = naming_a_letter(stock_now, [shop, pen()], state);
        told(&before.reader, &after.reader).1
    };
    // The letter is not in its module, so that nothing but the module says where the import led.
    let of_the_entry = "broken before 1 stock/src/b#<file> perhaps depends on stock/manifest#shop";
    let of_the_user = "broken before 1 stock/src/b#<file> depends on stock/manifest#stock";
    let of_the_package = "broken before 1 stock/src/b#<file> depends on shop/manifest#shop";
    assert_eq!(
        [
            told(
                stock("store", "shop", "store"),
                renamed(),
                imported_and_used
            ),
            told(stock("pen", "pen", "shop"), renamed(), imported_and_used),
            told(stock("pen", "pen", "shop"), as_it_was(), imported_and_used),
            // A use without an import is told of the manifest that gives its name another meaning.
            told(stock("store", "shop", "store"), renamed(), used),
            told(stock("pen", "pen", "shop"), renamed(), used),
        ],
        [
            [of_the_entry],
            [of_the_entry],
            [of_the_entry],
            [of_the_package],
            [of_the_user],
        ]
    );
}

#[test]
fn a_manifest_that_counts_modules_from_elsewhere_reaches_the_packages_that_are_built_from_it() {
    let world = |shop| built_from_shop(stock_with(&[("shop", "shop")]), shop);
    let rooted = |root| world(Some(shop_at(root)));
    let before = rooted("shop/old");
    let told = |after: Graph| {
        let delta = Delta::between(&before.reader, &after.reader).unwrap();
        let answer = impact(&before.engine(), &after.engine(), &delta, &wide(), None).unwrap();
        (consumers(&answer.result), answer.gaps().to_vec())
    };
    // What is not understood of the manifest may be what leads to the module.
    let unread = Gap {
        path: Some(path("shop/manifest")),
        ..Gap::new(GapReason::NamesUnread)
    };
    let not_understood = with_reader(rooted("shop/gone"), |reader| {
        reader.with_gaps(vec![unread.clone()])
    });
    // A new file that was not read may hold the module, wherever it stands.
    let large = Gap {
        path: Some(path("shop/other.rs")),
        ..Gap::new(GapReason::FileTooLarge)
    };
    let beside_a_large_one = with_reader(rooted("shop/gone"), |reader| {
        reader.with_gaps(vec![large.clone()])
    });
    // One that cannot be parsed declares no package at all.
    let broken = Gap {
        reason: GapReason::GrammarError,
        ..unread.clone()
    };
    let not_parsed = with_reader(world(None), |reader| reader.with_gaps(vec![broken.clone()]));
    let used = "before 1 stock/src/b#<file> depends on shop/manifest#shop".to_owned();
    assert_eq!(
        [
            rooted("shop/new"),
            rooted("shop/gone"),
            not_understood,
            beside_a_large_one,
            not_parsed,
        ]
        .map(told),
        [
            (vec![used.clone()], Vec::new()),
            (vec![format!("broken {used}")], Vec::new()),
            (vec![used.clone()], vec![unread]),
            (vec![used.clone()], vec![large]),
            (vec![used], vec![broken]),
        ]
    );
}

#[test]
fn a_feature_reaches_what_stands_under_it_and_under_what_it_switches_on_now() {
    let with = |fast: &[&str]| {
        let mut shop = a_package("shop", Ecosystem::cargo(), "shop");
        let named = |own: &str, on: &[&str]| {
            let on = on.iter().map(|one| (*one).to_owned()).collect();
            (own.to_owned(), on)
        };
        shop.features = [named("fast", fast), named("loud", &[]), named("quiet", &[])].into();
        let mut all = Repository::default();
        for feature in ["fast", "loud", "quiet"] {
            let at = format!("shop/src/{feature}.rs");
            let module = format!("shop::src::{feature}");
            all = all.file(&at, &module, "fn a", |file| {
                let own = file.declare(DeclarationKind::Function, "fn a", "a");
                own.conditions = under(&[&format!("feature = \"{feature}\"")]);
            });
        }
        all.package(shop).graph()
    };
    let (before, after) = (with(&[]), with(&["quiet"]));
    let link = |file| format!("before 1 shop/src/{file}#<file> depends on shop/manifest#shop");
    assert_eq!(
        told(&before.reader, &after.reader).1,
        [link("fast"), link("quiet")]
    );
}

#[test]
fn a_package_that_only_closed_code_needs_otherwise_is_no_change_for_who_may_not_read_it() {
    let (before, after) = (
        world(needing("shop", Some(("^1", "1.0"))), &[]),
        world(needing("shop", Some(("^2", "2.0"))), &[]),
    );
    let seen = |open: &str| {
        let repository = RepositoryId::parse("widgets").unwrap();
        let scope = Scope::default().open_below(repository, directory(open));
        let before = Visible::of(Some(&before.reader), &scope).unwrap();
        let after = Visible::of(Some(&after.reader), &scope).unwrap();
        told(&before, &after)
    };
    assert_eq!(seen("stock"), (Vec::new(), Vec::new()));
    // What the lock file holds may stand where nobody may look.
    assert_eq!(
        seen("shop"),
        (
            vec![(version("^1"), version("^2"))],
            vec![format!("before 1 {READER}")]
        )
    );
}
