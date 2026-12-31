//! What the reader of Composer states of the packages of a repository.
#![cfg(test)]

use yw_code_languages::{Languages, ManifestFiles, ManifestReport};
use yw_code_model::names::{Directory, Ecosystem, RelativePath};
use yw_code_model::packages::{Dependency, Package};

fn path(text: &str) -> RelativePath {
    RelativePath::parse(text).unwrap()
}

/// What the manifests among these files say. A file without a text only stands there.
fn composer(files: &[(&str, &str)]) -> ManifestReport {
    let languages = Languages::standard();
    let reader = languages
        .manifests()
        .find(|reader| reader.ecosystem() == Ecosystem::composer())
        .expect("a reader");
    let mut known = ManifestFiles::new(files.iter().map(|(file, _)| path(file)));
    for (file, text) in files {
        if reader.reads(path(file).file_name()) {
            known.add(path(file), text.as_bytes().to_vec());
        }
    }
    reader.packages(&known)
}

fn directory(text: &str) -> Directory {
    Directory::try_from(text.to_owned()).unwrap()
}

fn package<'a>(report: &'a ManifestReport, name: &str) -> &'a Package {
    let found = report.packages.iter().find(|package| package.name == name);
    found.unwrap_or_else(|| panic!("no package {name} in {report:?}"))
}

fn dependency<'a>(package: &'a Package, name: &str) -> &'a Dependency {
    let found = package.dependencies.iter().find(|one| one.name == name);
    found.unwrap_or_else(|| panic!("no dependency {name} of {}", package.name))
}

/// The gaps, each as its reason, its file, its line and its detail.
fn gaps(report: &ManifestReport) -> Vec<String> {
    let told = report.gaps.iter().map(|gap| {
        let file = gap.path.as_ref().map_or("", |path| path.as_str());
        let line = gap.site.map_or(0, |site| site.place.line);
        let detail = gap.detail.as_deref().unwrap_or_default();
        format!("{:?} {file}:{line} {detail}", gap.reason)
    });
    told.collect()
}

/// The roots, each as its directory, its prefix and whether it is there for tests.
fn roots(package: &Package) -> Vec<String> {
    let told = package.roots.iter().map(|root| {
        let test = if root.test { " test" } else { "" };
        let directory = root.directory.path().map_or(".", |path| path.as_str());
        format!("{directory} {}{test}", root.prefix.join("/"))
    });
    told.collect()
}

#[test]
fn a_package_has_a_root_for_each_way_to_load_its_code() {
    let manifest = r#"{
    "name": "acme/shop",
    "version": "1.2.0",
    "autoload": {
        "psr-4": {"Acme\\Shop\\": ["src/", "more"], "": "any/", "Acme\\Two\\": "more"},
        "psr-0": {"Acme_Old_": "old/"},
        "classmap": ["maps/", "single/One.php"],
        "files": ["src/functions.php", "boot/start.php"]
    },
    "autoload-dev": {
        "psr-4": {"Acme\\Shop\\Tests\\": "tests/",
            "Acme\\Gone\\": "gone/"}
    }
}"#;
    let report = composer(&[
        ("lib/shop/composer.json", manifest),
        ("lib/shop/src/functions.php", ""),
        ("lib/shop/more/A.php", ""),
        ("lib/shop/any/A.php", ""),
        ("lib/shop/old/A.php", ""),
        ("lib/shop/maps/A.php", ""),
        ("lib/shop/single/One.php", ""),
        ("lib/shop/boot/start.php", ""),
        ("lib/shop/tests/ATest.php", ""),
    ]);
    let shop = package(&report, "acme/shop");
    assert_eq!(shop.version.as_deref(), Some("1.2.0"));
    assert_eq!(shop.directory, directory("lib/shop"));
    assert_eq!(
        roots(shop),
        [
            "lib/shop/any ",
            "lib/shop/boot ",
            "lib/shop/maps ",
            "lib/shop/more Acme/Shop",
            "lib/shop/more Acme/Two",
            "lib/shop/old ",
            "lib/shop/single ",
            // Its files are named one by one too, which says nothing new of the directory.
            "lib/shop/src Acme/Shop",
            "lib/shop/tests Acme/Shop/Tests test",
        ]
    );
    assert_eq!(
        gaps(&report),
        ["UnresolvedName lib/shop/composer.json:12 gone/"]
    );
}

#[test]
fn a_dependency_has_the_versions_and_the_namespaces_that_the_lock_file_states() {
    let manifest = r#"{
    "name": "acme/shop",
    "require": {"php": ">=8.2", "ext-json": "*", "acme/mail": "^2.0", "acme/free": "*"},
    "require-dev": {"acme/check": "^1.0"}
}"#;
    let lock = r#"{
    "packages": [{
        "name": "acme/mail", "version": "v2.3.1",
        "autoload": {
            "psr-4": {"Acme\\Mail\\": "src/", "Acme\\Post\\": "post/"},
            "psr-0": {"Old_Mail": "old/", "Acme\\Old\\": "old/"},
            "files": ["functions.php"]
        }
    }],
    "packages-dev": [{"name": "acme/check", "version": "1.0.4", "autoload": {"classmap": ["src/"]}}]
}"#;
    let report = composer(&[("composer.json", manifest), ("composer.lock", lock)]);
    let shop = package(&report, "acme/shop");
    // What the platform brings is no package.
    let names: Vec<_> = shop
        .dependencies
        .iter()
        .map(|one| one.name.as_str())
        .collect();
    assert_eq!(names, ["acme/check", "acme/free", "acme/mail"]);
    let mail = dependency(shop, "acme/mail");
    assert_eq!(mail.requirement.as_deref(), Some("^2.0"));
    assert_eq!(mail.locked, ["v2.3.1"]);
    assert_eq!(
        mail.imported_as,
        [
            vec!["Acme", "Mail"],
            vec!["Acme", "Post"],
            vec!["Acme", "Old"]
        ]
    );
    assert_eq!(
        mail.site.map(|site| (site.place.line, site.place.column)),
        Some((3, 50))
    );
    assert!(!mail.development);
    let check = dependency(shop, "acme/check");
    assert!(check.development);
    assert_eq!(check.locked, ["1.0.4"]);
    assert!(dependency(shop, "acme/free").locked.is_empty());
}

#[test]
fn a_dependency_that_stands_in_the_repository_is_found_there() {
    let root = r#"{
    "name": "acme/all",
    "repositories": [{"type": "path", "url": "modules/*"}, {"type": "vcs", "url": "other"}],
    "require": {"acme/mail": "*", "acme/post": "*", "acme/far": "*"}
}"#;
    let post = r#"{"name": "acme/post", "require": {"acme/mail": "*"}, "autoload": {"psr-4": {"Acme\\Post\\": ""}}}"#;
    let mail = r#"{"name": "acme/mail", "autoload": {"psr-4": {"Acme\\Mail\\": "src/"}}}"#;
    let report = composer(&[
        ("composer.json", root),
        ("packages/post/composer.json", post),
        ("modules/mail/composer.json", mail),
        ("modules/mail/src/A.php", ""),
    ]);
    let all = package(&report, "acme/all");
    let mail = dependency(all, "acme/mail");
    assert_eq!(mail.local, Some(directory("modules/mail")));
    // Without a lock file its own manifest says how its code is named.
    assert_eq!(mail.imported_as, [vec!["Acme", "Mail"]]);
    assert_eq!(
        dependency(all, "acme/post").local,
        Some(directory("packages/post"))
    );
    assert_eq!(dependency(all, "acme/far").local, None);
    let post = package(&report, "acme/post");
    assert_eq!(roots(post), ["packages/post Acme/Post"]);
    assert_eq!(
        dependency(post, "acme/mail").local,
        Some(directory("modules/mail"))
    );
}

#[test]
fn a_manifest_that_cannot_be_read_is_a_gap_and_the_others_are_read() {
    let report = composer(&[
        (
            "a/composer.json",
            "{\n  \"name\": \"acme/a\",\n  \"require\": {,}\n}",
        ),
        ("b/composer.json", "{\"name\": \"acme/b\"}"),
        ("b/composer.lock", "[]"),
        ("c/composer.json", "[1]"),
        ("d/composer.json", "{\"description\": \"no name\"}"),
    ]);
    let names: Vec<_> = report
        .packages
        .iter()
        .map(|one| one.name.as_str())
        .collect();
    assert_eq!(names, ["acme/b", "__root__"]);
    let told = gaps(&report);
    assert_eq!(told.len(), 3, "{told:?}");
    assert!(
        told[0].starts_with("GrammarError a/composer.json:3 "),
        "{told:?}"
    );
    assert!(
        told[1].starts_with("GrammarError b/composer.lock:1 "),
        "{told:?}"
    );
    assert!(
        told[2].starts_with("GrammarError c/composer.json:1 "),
        "{told:?}"
    );
}

#[test]
fn of_several_packages_of_one_name_the_one_counts_that_the_manifest_points_to() {
    let root = r#"{
    "name": "acme/all",
    "repositories": {"near": {"type": "path", "url": "./near/acme-*"}},
    "require": {"acme/mail": "*"}
}"#;
    let mail = r#"{"name": "acme/mail"}"#;
    let post = r#"{"name": "acme/post", "require": {"acme/mail": "*"}}"#;
    let report = composer(&[
        ("composer.json", root),
        ("near/acme-mail/composer.json", mail),
        ("near/mail/composer.json", mail),
        ("vendor/acme/mail/composer.json", mail),
        ("post/composer.json", post),
    ]);
    let local = |name| {
        dependency(package(&report, name), "acme/mail")
            .local
            .clone()
    };
    assert_eq!(local("acme/all"), Some(directory("near/acme-mail")));
    assert_eq!(local("acme/post"), None);
}

#[test]
fn a_lock_file_holds_for_the_packages_below_it_that_were_locked_with_it() {
    let all = r#"{"name": "acme/all", "replace": {"acme/post": "self.version"}}"#;
    let lock = r#"{"packages": [
        {"name": "acme/mail", "version": "2.0.0"}, {"name": "acme/shop", "version": "1.0.0"}
    ]}"#;
    let needs_mail = |name| format!(r#"{{"name": "{name}", "require": {{"acme/mail": "*"}}}}"#);
    let (post, shop, apart) = (
        needs_mail("acme/post"),
        needs_mail("acme/shop"),
        needs_mail("acme/apart"),
    );
    let report = composer(&[
        ("composer.json", all),
        ("composer.lock", lock),
        ("packages/post/composer.json", &post),
        ("packages/shop/composer.json", &shop),
        ("packages/apart/composer.json", &apart),
    ]);
    let locked = |name| {
        dependency(package(&report, name), "acme/mail")
            .locked
            .clone()
    };
    assert_eq!(locked("acme/post"), ["2.0.0"]);
    assert_eq!(locked("acme/shop"), ["2.0.0"]);
    assert!(locked("acme/apart").is_empty());
}
