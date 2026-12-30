//! What the reader of npm states of the packages of a repository.
#![cfg(test)]

use yw_code_languages::{Languages, ManifestFiles, ManifestReport};
use yw_code_model::names::{Directory, Ecosystem, RelativePath};
use yw_code_model::packages::{Dependency, Package};

fn path(text: &str) -> RelativePath {
    RelativePath::parse(text).unwrap()
}

/// What the manifests among these files say. A file without a text only stands there.
fn npm(files: &[(&str, &str)]) -> ManifestReport {
    let languages = Languages::standard();
    let reader = languages
        .manifests()
        .find(|reader| reader.ecosystem() == Ecosystem::npm())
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

/// The roots in their order, each as its prefix and the directory or the file that it stands for.
fn roots(package: &Package) -> Vec<String> {
    let told = package.roots.iter().map(|root| {
        let directory = root.directory.path().map_or(".", |path| path.as_str());
        format!("{} -> {directory}", root.prefix.join("/"))
    });
    told.collect()
}

#[test]
fn a_package_is_imported_by_its_name_from_the_files_that_its_manifest_names() {
    for (manifest, files, expected, missing) in [
        (r#"{"name": "post"}"#, vec![], vec!["post -> lib"], None),
        (
            r#"{"name": "post", "main": "./src/main.js"}"#,
            vec!["lib/src/main.ts"],
            vec!["post -> lib/src/main", "post -> lib"],
            None,
        ),
        (
            r#"{"name": "@acme/post", "types": "src/index.d.ts"}"#,
            vec!["lib/src/index.d.ts"],
            vec!["@acme/post -> lib/src", "@acme/post -> lib"],
            None,
        ),
        // What a build writes stands for the source that it is made of.
        (
            r#"{"name": "post", "main": "dist/index.js"}"#,
            vec!["lib/src/index.ts"],
            vec!["post -> lib/src", "post -> lib"],
            None,
        ),
        (
            r#"{"name": "post", "exports": "./send.js", "main": "gone.js"}"#,
            vec!["lib/send.js"],
            vec!["post -> lib/send", "post -> lib"],
            None,
        ),
        (
            r#"{"name": "post", "exports": {
                ".": {"types": "./gone.d.ts", "import": {"default": "./src/index.ts"}},
                "./send": "./src/post/send.ts",
                "./parts/*": "./src/parts/*.ts",
                "./package.json": "./package.json",
                "./closed": null}}"#,
            vec![
                "lib/src/index.ts",
                "lib/src/post/send.ts",
                "lib/src/parts/a.ts",
            ],
            vec![
                "post -> lib/src",
                "post/send -> lib/src/post/send",
                "post/parts -> lib/src/parts",
                "post -> lib",
            ],
            None,
        ),
        (
            r#"{"name": "post", "main": "gone.js"}"#,
            vec![],
            vec!["post -> lib"],
            Some("UnresolvedName lib/package.json:1 gone.js"),
        ),
    ] {
        let mut all = vec![("lib/package.json", manifest)];
        all.extend(files.into_iter().map(|file| (file, "")));
        let report = npm(&all);
        assert_eq!(roots(&report.packages[0]), expected, "{manifest}");
        let missing: Vec<&str> = missing.into_iter().collect();
        assert_eq!(gaps(&report), missing, "{manifest}");
    }
}

#[test]
fn an_alias_of_the_configuration_leads_to_the_directory_or_the_file_that_it_stands_for() {
    let manifest = r#"{"name": "shop"}"#;
    let config = r#"{
  // The names that the code is imported by.
  "compilerOptions": {
    "baseUrl": "./src", /* and what follows is counted from there */
    "paths": {
      "@/*": ["*", "../made/*"],
      "@post": ["post/index.ts"],
      "*.css": ["styles"],
      "~/*": ["gone/*"],
    },
  },
}"#;
    let report = npm(&[
        ("web/package.json", manifest),
        ("web/tsconfig.json", config),
        ("web/src/post/index.ts", ""),
        ("web/made/a.ts", ""),
    ]);
    assert_eq!(
        roots(package(&report, "shop")),
        [
            "shop -> web",
            "@ -> web/src",
            "@ -> web/made",
            "@post -> web/src/post",
            " -> web/src",
        ]
    );
    assert_eq!(
        gaps(&report),
        [
            "UnresolvedName web/tsconfig.json:8 *.css",
            "UnresolvedName web/tsconfig.json:9 gone/*",
        ]
    );
}

#[test]
fn the_configuration_of_a_package_is_the_nearest_one_with_what_it_extends() {
    let shared = r#"{"compilerOptions": {"paths": {"@/*": ["./shared/*"]}}}"#;
    let own = r#"{"compilerOptions": {"paths": {"@/*": ["./own/*"]}}}"#;
    let extending = r#"{"extends": ["@tsconfig/strict", "../tsconfig.base"]}"#;
    let round = r#"{"extends": "./tsconfig.json"}"#;
    let report = npm(&[
        ("tsconfig.base.json", shared),
        ("tsconfig.json", shared),
        ("shared/a.ts", ""),
        ("a/package.json", r#"{"name": "a"}"#),
        ("a/tsconfig.json", extending),
        ("b/package.json", r#"{"name": "b"}"#),
        ("c/package.json", r#"{"name": "c"}"#),
        ("c/jsconfig.json", own),
        ("c/own/a.js", ""),
        ("d/package.json", r#"{"name": "d"}"#),
        ("d/tsconfig.json", round),
        ("e/package.json", r#"{"name": "e"}"#),
        ("e/tsconfig.json", r#"{"extends": "./gone.json"}"#),
    ]);
    let told: Vec<_> = report.packages.iter().map(roots).collect();
    let expected: [&[&str]; 5] = [
        &["a -> a", "@ -> shared"],
        &["b -> b", "@ -> shared"],
        &["c -> c", "@ -> c/own"],
        &["d -> d"],
        &["e -> e"],
    ];
    assert_eq!(told, expected);
    assert_eq!(
        gaps(&report),
        ["UnresolvedName e/tsconfig.json:1 ./gone.json"]
    );
}

#[test]
fn an_alias_that_two_configurations_of_a_package_use_for_other_directories_leads_nowhere() {
    let one = r#"{"compilerOptions": {"paths": {"@/*": ["./src/*"], "post/*": ["./src/*"]}}}"#;
    let other = r#"{"compilerOptions": {"paths": {"@/*": ["./src/*"]}}}"#;
    let report = npm(&[
        ("package.json", r#"{"name": "shop"}"#),
        ("page/tsconfig.json", one),
        ("page/src/a.ts", ""),
        ("server/tsconfig.json", other),
        ("server/src/a.ts", ""),
    ]);
    assert_eq!(
        roots(package(&report, "shop")),
        ["shop -> .", "post -> page/src"]
    );
}

#[test]
fn a_dependency_has_the_name_of_its_package_and_the_one_that_code_uses() {
    let manifest = r#"{
  "name": "shop",
  "dependencies": {
    "post": "npm:acme-mail@1",
    "@acme/cart": "^2.0.0",
    "plain": "1.x"
  },
  "devDependencies": {"check": "*"},
  "peerDependencies": {"plain": "*", "page": "18"}
}"#;
    let report = npm(&[("package.json", manifest)]);
    let shop = package(&report, "shop");
    let told: Vec<_> = shop
        .dependencies
        .iter()
        .map(|one| {
            let names: Vec<_> = one.imported_as.iter().map(|own| own.join("/")).collect();
            let line = one.site.map_or(0, |site| site.place.line);
            let wanted = one.requirement.as_deref().unwrap_or_default();
            (one.name.as_str(), names, wanted, one.development, line)
        })
        .collect();
    assert_eq!(
        told,
        [
            (
                "@acme/cart",
                vec!["@acme/cart".to_owned()],
                "^2.0.0",
                false,
                5
            ),
            (
                "acme-mail",
                vec!["post".to_owned()],
                "npm:acme-mail@1",
                false,
                4
            ),
            ("check", vec![], "*", true, 8),
            ("page", vec![], "18", false, 9),
            ("plain", vec![], "1.x", false, 6),
        ]
    );
}

#[test]
fn a_package_of_the_repository_is_found_where_it_stands() {
    let root = r#"{"private": true, "workspaces": ["packages/*", "!packages/old", "apps/**"],
        "dependencies": {"tool": "1"}}"#;
    let shop = r#"{"name": "shop", "dependencies": {"mail": "^1.0.0", "cart": "workspace:*",
        "side": "file:../../side", "old": "1", "far": "2", "tool": "2"}}"#;
    let report = npm(&[
        ("package.json", root),
        (
            "packages/mail/package.json",
            r#"{"name": "mail", "version": "1.0.0"}"#,
        ),
        ("packages/old/package.json", r#"{"name": "old"}"#),
        ("apps/web/cart/package.json", r#"{"name": "cart"}"#),
        ("apps/shop/package.json", shop),
        ("side/package.json", r#"{"name": "side"}"#),
        ("far/package.json", r#"{"name": "far"}"#),
        // It only says how the files beside it are read.
        ("apps/shop/made/package.json", r#"{"type": "module"}"#),
    ]);
    assert_eq!(report.packages.len(), 7);
    let shop = package(&report, "shop");
    for (name, place) in [
        ("mail", Some("packages/mail")),
        ("cart", Some("apps/web/cart")),
        ("side", Some("side")),
        // Neither is one of the packages that are built together with it.
        ("old", None),
        ("far", None),
    ] {
        let local = dependency(shop, name).local.clone();
        assert_eq!(local, place.map(directory), "{name}");
    }
    // Every package of them can import what the one around it needs.
    let tool = dependency(package(&report, "mail"), "tool");
    assert_eq!(tool.manifest, path("package.json"));
    assert_eq!(dependency(shop, "tool").requirement.as_deref(), Some("2"));
}

const LOCKED: &str = r#"{"name": "shop", "dependencies": {
    "mail": "1", "@acme/cart": "1", "post": "npm:real@1", "gone": "1"}}"#;

/// The versions that a lock file holds of the dependencies of [`LOCKED`].
fn locked(file: &str, text: &str) -> (Vec<String>, Vec<String>) {
    let report = npm(&[("shop/package.json", LOCKED), (file, text)]);
    let shop = package(&report, "shop");
    let versions = ["@acme/cart", "gone", "mail", "real"]
        .map(|name| format!("{name} {}", dependency(shop, name).locked.join(" ")));
    (versions.to_vec(), gaps(&report))
}

#[test]
fn a_lock_file_states_the_versions_of_a_dependency() {
    for (file, text) in [
        (
            "package-lock.json",
            r#"{"lockfileVersion": 3, "packages": {
                "": {"name": "shop", "version": "9.0.0"},
                "node_modules/mail": {"version": "1.2.0", "dependencies": {"gone": "7.0.0"}},
                "node_modules/@acme/cart": {"version": "1.0.0", "bin": {"version": "7"}},
                "node_modules/post": {"name": "real", "version": "1.1.0"},
                "node_modules/far": {"resolved": "far", "link": true},
                "node_modules/@acme/cart/node_modules/\u006dail": {"version": "1.0.0-a.1"}}}"#,
        ),
        (
            "shop/package-lock.json",
            r#"{"lockfileVersion": 1, "dependencies": {
                "mail": {"version": "1.2.0", "requires": {"gone": "7.0.0"}},
                "@acme/cart": {"version": "1.0.0", "dependencies": {
                    "mail": {"version": "1.0.0-a.1"}}},
                "post": {"version": "npm:real@1.1.0"}}}"#,
        ),
        (
            "pnpm-lock.yaml",
            "lockfileVersion: 5.4\n\npackages:\n\n  /mail/1.2.0:\n    resolution: {integrity: a}\n    \
             dependencies:\n      gone: 7.0.0\n\n  /mail/1.0.0-a.1_far@2.0.0:\n    dev: false\n\n  \
             /@acme/cart/1.0.0:\n    dev: false\n\n  /real/1.1.0:\n    dev: false\n",
        ),
        (
            "pnpm-lock.yaml",
            "lockfileVersion: '6.0'\n\npackages:\n\n  /mail@1.2.0:\n    dev: false\n\n  \
             /mail@1.0.0-a.1(far@2.0.0):\n    dev: false\n\n  /@acme/cart@1.0.0:\n    dev: false\n\n  \
             /real@1.1.0:\n    dev: false\n",
        ),
        (
            "pnpm-lock.yaml",
            "lockfileVersion: '9.0'\n\nimporters:\n\n  gone@7.0.0:\n    a: b\n\npackages:\n\n  \
             mail@1.2.0:\n    resolution: {integrity: a}\n\n  mail@1.0.0-a.1:\n    \
             resolution: {integrity: a}\n\n  '@acme/cart@1.0.0':\n    resolution: {integrity: a}\n\n  \
             real@1.1.0:\n    resolution: {integrity: a}\n\nsnapshots:\n\n  gone@7.0.0: {}\n",
        ),
        (
            "yarn.lock",
            "# yarn lockfile v1\n\n\nmail@1, mail@^1.0.0:\n  version \"1.2.0\"\n  dependencies:\n    \
             gone \"7.0.0\"\n\nmail@a:\n  version \"1.0.0-a.1\"\n\n\"@acme/cart@1\":\n  \
             version \"1.0.0\"\n\n\"post@npm:real@1\":\n  version \"1.1.0\"\n",
        ),
        (
            "yarn.lock",
            "__metadata:\n  version: 8\n  cacheKey: 10\n\n\"mail@npm:1, mail@npm:^1.0.0\":\n  \
             version: 1.2.0\n  resolution: \"mail@npm:1.2.0\"\n  dependencies:\n    \
             gone: \"npm:7.0.0\"\n\n\"mail@npm:a\":\n  version: 1.0.0-a.1\n\n\
             \"@acme/cart@npm:1\":\n  version: 1.0.0\n\n\"post@npm:real@1\":\n  version: 1.1.0\n\n\
             \"gone@workspace:gone\":\n  version: 0.0.0-use.local\n",
        ),
    ] {
        let (versions, gaps) = locked(file, text);
        assert_eq!(
            versions,
            [
                "@acme/cart 1.0.0",
                "gone ",
                "mail 1.0.0-a.1 1.2.0",
                "real 1.1.0"
            ],
            "{text}"
        );
        assert_eq!(gaps, [""; 0], "{text}");
    }
}

#[test]
fn a_lock_file_that_is_not_understood_leaves_the_versions_open() {
    let deep = format!(
        "{{\"lockfileVersion\": 3, \"packages\": {}",
        "[".repeat(100_000)
    );
    for (file, text, expected) in [
        (
            "package-lock.json",
            "{\n\"lockfileVersion\": 4, \"packages\": {\"node_modules/mail\": {\"version\": \"1.0.0\"}}}",
            "VersionUnknown package-lock.json:2 the format of the lock file is not known",
        ),
        (
            "pnpm-lock.yaml",
            "lockfileVersion: '12.0'\npackages:\n  mail@1.0.0:\n",
            "VersionUnknown pnpm-lock.yaml:1 the format of the lock file is not known",
        ),
        (
            "yarn.lock",
            "mail@1:\n  version \"1.0.0\"\n",
            "VersionUnknown yarn.lock:1 the format of the lock file is not known",
        ),
        (
            "package-lock.json",
            "{\"lockfileVersion\": 3, \"packages\": {\n\"node_modules/mail\" \"1\"}}",
            "GrammarError package-lock.json:2 the text is no JSON",
        ),
        (
            "package-lock.json",
            &deep,
            "GrammarError package-lock.json:1 the text is nested too deep",
        ),
    ] {
        let (versions, gaps) = locked(file, text);
        assert_eq!(
            versions,
            ["@acme/cart ", "gone ", "mail ", "real "],
            "{text:.80}"
        );
        assert_eq!(gaps, [expected], "{text:.80}");
    }
}

#[test]
fn a_lock_file_is_read_up_to_64_mib() {
    let beginning =
        r#"{"lockfileVersion": 3, "packages": {"node_modules/mail": {"version": "1.2.0"}}"#;
    let room = 64 * 1024 * 1024 - beginning.len() - 1;
    for (more, version, told) in [
        (0, "mail 1.2.0", None),
        (
            1,
            "mail ",
            Some("FileTooLarge package-lock.json:0 a manifest is read up to a size of 64 MiB"),
        ),
    ] {
        let text = format!("{beginning}{}}}", " ".repeat(room + more));
        let (versions, gaps) = locked("package-lock.json", &text);
        assert_eq!(versions[2], version);
        assert_eq!(gaps, told.into_iter().collect::<Vec<_>>());
    }
}

#[test]
fn a_manifest_that_is_broken_leaves_a_gap_and_the_others_their_packages() {
    let report = npm(&[
        ("a/package.json", "{\n\"name\": }"),
        ("b/package.json", r#"{"name": "b"}"#),
        ("b/tsconfig.json", "{\"compilerOptions\": /* {}\n"),
        ("c/package.json", "[]"),
    ]);
    let names: Vec<_> = report
        .packages
        .iter()
        .map(|one| one.name.as_str())
        .collect();
    assert_eq!(names, ["b"]);
    let told = gaps(&report);
    let files: Vec<_> = told
        .iter()
        .filter_map(|gap| gap.split_whitespace().nth(1))
        .collect();
    assert_eq!(
        files,
        ["a/package.json:2", "b/tsconfig.json:2", "c/package.json:1"]
    );
}
