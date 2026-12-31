//! What the readers of manifests state of the packages of a repository.
#![cfg(test)]

use yw_code_languages::{Languages, ManifestFiles, ManifestReport};
use yw_code_model::gaps::GapReason;
use yw_code_model::names::{Directory, Ecosystem, RelativePath};
use yw_code_model::packages::{Dependency, Package};

fn path(text: &str) -> RelativePath {
    RelativePath::parse(text).unwrap()
}

/// What the manifests among these files say. A file without a text only stands there.
fn cargo(files: &[(&str, &str)]) -> ManifestReport {
    let languages = Languages::standard();
    let reader = languages
        .manifests()
        .find(|reader| reader.ecosystem() == Ecosystem::cargo())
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

const WORKSPACE: &str = "\
[workspace]
members = [\"crates/*\"]
exclude = [\"crates/apart\"]
[workspace.package]
version = \"2.1.0\"
[workspace.dependencies]
serde = \"1.0\"
mail = { package = \"acme-mail\", path = \"crates/mail\" }
";

#[test]
fn a_member_takes_from_its_workspace_what_it_leaves_to_it() {
    let app = "\
[package]
name = \"acme-app\"
version.workspace = true
[dependencies]
serde.workspace = true
mail = { workspace = true, features = [\"a\"] }
gone.workspace = true
";
    let mail = "[package]\nname = \"acme-mail\"\nversion = \"0.3.0\"\n";
    let apart = "[package]\nname = \"apart\"\nversion.workspace = true\n";
    let report = cargo(&[
        ("Cargo.toml", WORKSPACE),
        ("crates/app/Cargo.toml", app),
        ("crates/mail/Cargo.toml", mail),
        ("crates/apart/Cargo.toml", apart),
    ]);
    let names: Vec<_> = report
        .packages
        .iter()
        .map(|one| one.name.as_str())
        .collect();
    assert_eq!(names, ["apart", "acme-app", "acme-mail"]);
    let app = package(&report, "acme-app");
    assert_eq!(app.version.as_deref(), Some("2.1.0"));
    assert_eq!(app.directory, directory("crates/app"));
    assert_eq!(app.manifest, path("crates/app/Cargo.toml"));

    let serde = dependency(app, "serde");
    assert_eq!(serde.requirement.as_deref(), Some("1.0"));
    // The manifest of the workspace is the one that names it.
    assert_eq!(serde.manifest, path("Cargo.toml"));
    assert_eq!(serde.site.map(|site| site.place.line), Some(7));

    let mail = dependency(app, "acme-mail");
    assert_eq!(mail.imported_as, [["mail"]]);
    assert_eq!(mail.local, Some(directory("crates/mail")));

    // What is left to a workspace that does not say it, or to none, is not known.
    assert_eq!(package(&report, "apart").version, None);
    let gaps: Vec<_> = report
        .gaps
        .iter()
        .map(|gap| (gap.reason, gap.path.clone(), gap.detail.as_deref()))
        .collect();
    assert_eq!(
        gaps,
        [
            (
                GapReason::VersionUnknown,
                Some(path("crates/apart/Cargo.toml")),
                Some("version")
            ),
            (
                GapReason::VersionUnknown,
                Some(path("crates/app/Cargo.toml")),
                Some("gone")
            ),
        ]
    );
}

#[test]
fn a_dependency_says_by_what_name_code_uses_it() {
    let app = "\
[package]
name = \"app\"
[dependencies]
post = { package = \"acme-mail\", path = \"../mail\", version = \"1\" }
acme-chat = { path = \"../chat\" }
serde = \"1\"
remote = { git = \"https://example.com/remote\" }
far = { path = \"../../../far\" }
[dev-dependencies]
probe = \"0.2\"
[target.'cfg(unix)'.dependencies]
unix-only = \"3\"
[build-dependencies]
maker = \"4\"
";
    let report = cargo(&[
        ("a/app/Cargo.toml", app),
        ("a/mail/Cargo.toml", "[package]\nname = \"acme-mail\"\n"),
        (
            "a/chat/Cargo.toml",
            "[package]\nname = \"acme-chat\"\n[lib]\nname = \"talk\"\n",
        ),
    ]);
    let app = package(&report, "app");
    for (name, imported_as, requirement, local, development) in [
        ("acme-mail", Some("post"), Some("1"), Some("a/mail"), false),
        ("acme-chat", Some("talk"), None, Some("a/chat"), false),
        ("serde", None, Some("1"), None, false),
        ("remote", None, None, None, false),
        ("far", None, None, None, false),
        ("probe", None, Some("0.2"), None, true),
        ("unix-only", Some("unix_only"), Some("3"), None, false),
        ("maker", None, Some("4"), None, false),
    ] {
        let told = dependency(app, name);
        let names: Vec<_> = imported_as.into_iter().map(|name| vec![name]).collect();
        assert_eq!(told.imported_as, names, "{name}");
        assert_eq!(told.requirement.as_deref(), requirement, "{name}");
        assert_eq!(told.local, local.map(directory), "{name}");
        assert_eq!(told.development, development, "{name}");
    }
    assert_eq!(app.dependencies.len(), 8);
}

#[test]
fn a_dependency_holds_every_version_that_the_lock_file_has_of_it() {
    let lock = "\
version = 4
[[package]]
name = \"serde\"
version = \"2.0.0\"
[[package]]
name = \"app\"
version = \"0.1.0\"
[[package]]
name = \"serde\"
version = \"1.0.9\"
";
    let app = "[package]\nname = \"app\"\n[dependencies]\nserde = \"1\"\nother = \"1\"\n";
    let locked = |files: &[(&str, &str)]| {
        let report = cargo(files);
        dependency(package(&report, "app"), "serde").locked.clone()
    };
    let both = ["1.0.9", "2.0.0"];
    assert_eq!(locked(&[("Cargo.toml", app), ("Cargo.lock", lock)]), both);
    // The lock file of a member is that of its workspace.
    assert_eq!(
        locked(&[
            ("Cargo.toml", "[workspace]\nmembers = [\"app\"]\n"),
            ("Cargo.lock", lock),
            ("app/Cargo.toml", app),
        ]),
        both
    );
    // One that stands above a package without a workspace is not its own.
    let apart = locked(&[("app/Cargo.toml", app), ("Cargo.lock", lock)]);
    assert!(apart.is_empty());

    let report = cargo(&[("Cargo.toml", app), ("Cargo.lock", "[[package]\n")]);
    assert_eq!(report.packages.len(), 1);
    assert_eq!(report.gaps.len(), 1);
    assert_eq!(report.gaps[0].path, Some(path("Cargo.lock")));
}

#[test]
fn the_roots_of_a_package_are_where_its_programs_and_its_library_stand() {
    let roots = |manifest: &str, files: &[&str]| -> Vec<(String, String, bool, bool)> {
        let mut all = vec![("a/Cargo.toml", manifest)];
        all.extend(files.iter().map(|file| (*file, "")));
        let report = cargo(&all);
        assert_eq!(report.packages.len(), 1, "{manifest}");
        report.packages[0]
            .roots
            .iter()
            .map(|root| {
                (
                    String::from(root.directory.clone()),
                    root.prefix.join("/"),
                    root.each_file_alone,
                    root.test,
                )
            })
            .collect()
    };
    let root = |directory: &str, prefix: &str, alone, test| {
        (directory.to_owned(), prefix.to_owned(), alone, test)
    };
    let plain = "[package]\nname = \"acme-mail\"\n";
    assert_eq!(
        roots(
            plain,
            &[
                "a/src/lib.rs",
                "a/src/main.rs",
                "a/src/bin/tool.rs",
                "a/tests/smoke.rs",
                "a/examples/show.rs",
                "a/benches/speed.rs",
            ]
        ),
        [
            root("a/src", "acme_mail", false, false),
            root("a/src/bin", "", true, false),
            root("a/tests", "", true, true),
            root("a/examples", "", true, false),
            root("a/benches", "", true, true),
        ]
    );
    let named = format!(
        "{plain}[lib]\nname = \"mail\"\npath = \"code/lib.rs\"\n[[bin]]\nname = \"tool\"\npath = \"tool/main.rs\"\n"
    );
    assert_eq!(
        roots(&named, &["a/code/lib.rs", "a/tool/main.rs"]),
        [
            root("a/code", "mail", false, false),
            root("a/tool", "", false, false)
        ]
    );
    // Cargo runs the script of a package unless its manifest says that there is none.
    let files = ["a/src/lib.rs", "a/build.rs"];
    assert_eq!(roots(plain, &files).len(), 2);
    assert_eq!(
        roots(&format!("{plain}build = false\n"), &files),
        [root("a/src", "acme_mail", false, false)]
    );
}

#[test]
fn a_file_that_is_no_entry_by_its_name_leaves_a_gap_when_a_manifest_makes_it_one() {
    for (entry, file, line) in [
        ("[lib]\npath = \"src/start.rs\"", "src/start.rs", 4),
        ("build = \"make.rs\"", "make.rs", 3),
    ] {
        let manifest = format!("[package]\nname = \"a\"\n{entry}\n");
        let report = cargo(&[("Cargo.toml", &manifest), (file, "")]);
        assert_eq!(report.packages[0].roots.len(), 1, "{entry}");
        assert_eq!(report.gaps.len(), 1, "{entry}");
        assert_eq!(report.gaps[0].reason, GapReason::UnresolvedName, "{entry}");
        assert_eq!(report.gaps[0].detail.as_deref(), Some(file));
        assert_eq!(report.gaps[0].site.map(|site| site.place.line), Some(line));
    }
}

#[test]
fn a_broken_manifest_is_a_gap_and_the_others_are_read() {
    let good = "[package]\nname = \"good\"\n";
    for (broken, line) in [
        ("[package]\nname = \n", Some(2)),
        ("[package]\nversion = \"1\"\n", Some(1)),
        ("[package]\nname = 1\n", Some(2)),
        ("\u{fffd}", None),
    ] {
        let files = [("good/Cargo.toml", good), ("bad/Cargo.toml", broken)];
        let report = if line.is_none() {
            let languages = Languages::standard();
            let reader = languages.manifests().next().unwrap();
            let mut known = ManifestFiles::new([]);
            known.add(path("good/Cargo.toml"), good.into());
            known.add(path("bad/Cargo.toml"), vec![0xff]);
            reader.packages(&known)
        } else {
            cargo(&files)
        };
        assert_eq!(report.packages.len(), 1, "{broken}");
        assert_eq!(report.gaps.len(), 1, "{broken}: {:?}", report.gaps);
        let gap = &report.gaps[0];
        assert_eq!(gap.reason, GapReason::GrammarError, "{broken}");
        assert_eq!(gap.path, Some(path("bad/Cargo.toml")), "{broken}");
        assert_eq!(gap.site.map(|site| site.place.line), line, "{broken}");
    }
}

#[test]
fn a_member_that_is_not_there_is_a_gap() {
    let workspace = "[workspace]\nmembers = [\"here\", \"gone\", \"none/*\"]\n";
    let report = cargo(&[
        ("Cargo.toml", workspace),
        ("here/Cargo.toml", "[package]\nname = \"here\"\n"),
    ]);
    let gaps: Vec<_> = report
        .gaps
        .iter()
        .map(|gap| gap.detail.as_deref())
        .collect();
    // A pattern that finds nothing is no mistake.
    assert_eq!(gaps, [Some("gone")]);
}
