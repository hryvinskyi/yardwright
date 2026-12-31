//! What the reader of npm states of the packages of a repository.
#![cfg(test)]

use yw_code_engine::Engine;
use yw_code_languages::{Languages, ManifestFiles, ManifestReport};
use yw_code_model::fakes::MemoryGraph;
use yw_code_model::gaps::StopReason;
use yw_code_model::names::{Directory, Ecosystem, RelativePath};
use yw_code_model::packages::{Dependency, Package, ReachedNames};
use yw_code_model::reader::{Budget, GraphReader};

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

/// The roots in their order, each as the names that it speaks of and the directory or the file that
/// they lead to. `/*` stands for the names behind a prefix without the prefix itself, and `/**` for
/// both.
fn roots(package: &Package) -> Vec<String> {
    let told = package.roots.iter().map(|root| {
        let prefix = root.prefix.join("/");
        let directory = root.directory.path().map_or(".", |path| path.as_str());
        let led = match root.reach.names {
            ReachedNames::Everything => format!("{prefix}/** -> {directory}"),
            ReachedNames::Itself => format!("{prefix} -> {directory}"),
            ReachedNames::Inside => format!("{prefix}/* -> {directory}"),
            ReachedNames::Nothing => format!("{prefix}/** -> nowhere"),
        };
        let whose = if root.reach.own_only {
            ", for its own files"
        } else {
            ""
        };
        led + whose
    });
    told.collect()
}

struct Unlimited;

impl Budget for Unlimited {
    fn stop(&self) -> Option<StopReason> {
        None
    }
}

/// Where a call of `make` leads in a file that imports it from a module of this name: each target
/// with how sure it is, or else the reasons why there is none. The other files that hold code each
/// declare a `make` of their own.
fn made_in(files: &[(&str, &str)], from: &str, module: &str) -> Vec<String> {
    let text = format!("import {{ make }} from '{module}';\nmake();\n");
    let languages = Languages::standard();
    let code = files
        .iter()
        .map(|(file, _)| (*file, "export function make() {}\n"))
        .chain([(from, text.as_str())]);
    let facts = code.filter_map(|(file, text)| {
        let adapter = languages.of(&path(file))?;
        let facts = adapter.extract(&path(file), text.as_bytes(), &Unlimited);
        Some((path(file), facts.unwrap()))
    });
    let graph = MemoryGraph::of(facts.collect()).unwrap();
    let graph = graph.with_packages(npm(files).packages);

    let at = u32::try_from(text.find("make()").unwrap()).unwrap();
    let call = graph.reference_at(&path(from), at).unwrap().unwrap();
    let engine = Engine::new(&graph, &Unlimited);
    let resolution = engine.target_of(call.id()).unwrap();
    if resolution.targets.is_empty() {
        let reasons = resolution.gaps.iter();
        return reasons.map(|gap| format!("{:?}", gap.reason)).collect();
    }
    let targets = resolution.targets.iter().map(|target| {
        let declared = graph.declaration(target.symbol).unwrap().unwrap();
        format!("{:?} {}", target.confidence, declared.file.path)
    });
    targets.collect()
}

/// Names that are imported, and where each leads.
type Leading<'a> = &'a [(&'a str, &'a str)];

/// A manifest with the other files beside it, where each name leads that is imported, and what is
/// not understood of the manifest.
type Imported<'a> = (&'a str, &'a [&'a str], Leading<'a>, &'a [&'a str]);

#[test]
fn a_name_inside_a_package_leads_to_what_the_package_offers_under_it_and_nowhere_else() {
    let app = r#"{"name": "app", "dependencies": {"kit": "file:../kit", "bag": "file:../kit"}}"#;
    let cases: [Imported<'_>; 20] = [
        (
            r#"{"name": "kit", "exports": {
                ".": "./src/index.ts", "./button": "./src/parts/button.ts"}}"#,
            &[
                "kit/src/index.ts",
                "kit/src/button.ts",
                "kit/src/parts/button.ts",
                "kit/src/other.ts",
                "kit/other.ts",
            ],
            &[
                ("kit", "Proven kit/src/index.ts"),
                ("kit/button", "Proven kit/src/parts/button.ts"),
                ("kit/other", "UnresolvedName"),
                // Another name for the package changes nothing of what it offers.
                ("bag/button", "Proven kit/src/parts/button.ts"),
                ("bag/other", "UnresolvedName"),
            ],
            &[],
        ),
        // The most exact name counts, also when it closes a part of what another one opens.
        (
            r#"{"name": "kit", "exports": {
                "./*": "./src/*.ts", "./inner/*": null, "./shut": null}}"#,
            &[
                "kit/src/index.ts",
                "kit/src/a.ts",
                "kit/src/inner.ts",
                "kit/src/inner/a.ts",
                "kit/src/shut.ts",
                "kit/src/shut/a.ts",
            ],
            &[
                ("kit", "UnresolvedName"),
                ("kit/a", "Proven kit/src/a.ts"),
                ("kit/inner/a", "UnresolvedName"),
                ("kit/shut", "UnresolvedName"),
                // What it closes are the names behind a name or that name alone, never both.
                ("kit/inner", "Proven kit/src/inner.ts"),
                ("kit/shut/a", "Proven kit/src/shut/a.ts"),
            ],
            &[],
        ),
        // A pattern that is not understood leads elsewhere than to the file of that path.
        (
            r#"{"name": "kit", "exports": {".": "./index.js", "./*-icon": "./src/*.js"}}"#,
            &[
                "kit/index.js",
                "kit/home-icon.js",
                "kit/hidden.js",
                "kit/src/home.js",
            ],
            &[
                ("kit", "Proven kit/index.js"),
                ("kit/home-icon", "UnresolvedName"),
                ("kit/hidden", "UnresolvedName"),
            ],
            &["NamesUnread kit/package.json:1 ./*-icon"],
        ),
        // It takes the names that it describes from a pattern that says less, and no others.
        (
            r#"{"name": "kit", "exports": {"./*": "./src/*.js", "./*-icon": "./made/*.js"}}"#,
            &[
                "kit/src/a.js",
                "kit/src/home-icon.js",
                "kit/src/deep/home-icon.js",
                "kit/made/home.js",
            ],
            &[
                ("kit/a", "Proven kit/src/a.js"),
                ("kit/home-icon", "UnresolvedName"),
                ("kit/deep/home-icon", "UnresolvedName"),
            ],
            &["NamesUnread kit/package.json:1 ./*-icon"],
        ),
        // An entry whose own beginning is longer says more of a name than the pattern does.
        (
            r#"{"name": "kit", "exports": {"./*": "./src/*.js", "./*-icon": "./made/*.js",
                "./icons/*": "./src/icons/*.js"}}"#,
            &[
                "kit/src/home-icon.js",
                "kit/src/icons/home-icon.js",
                "kit/made/home.js",
            ],
            &[
                ("kit/home-icon", "UnresolvedName"),
                ("kit/icons/home-icon", "Proven kit/src/icons/home-icon.js"),
            ],
            &["NamesUnread kit/package.json:1 ./*-icon"],
        ),
        // An entry with an ending behind its own names speaks only of names that are written with it.
        (
            r#"{"name": "kit", "exports": {"./*": "./src/*.js", "./*-icon": "./made/*.js",
                "./icons/*.js": "./src/icons/*.js"}}"#,
            &["kit/src/icons/home-icon.js", "kit/made/icons/home.js"],
            &[("kit/icons/home-icon", "UnresolvedName")],
            &["NamesUnread kit/package.json:1 ./*-icon"],
        ),
        (
            r#"{"name": "kit", "exports": {"./*": "./src/*.js", "./*-icon": "./made/*.js",
                "./icons/home-icon.js": "./src/icons/home-icon.js"}}"#,
            &["kit/src/icons/home-icon.js", "kit/made/icons/home.js"],
            &[("kit/icons/home-icon", "UnresolvedName")],
            &["NamesUnread kit/package.json:1 ./*-icon"],
        ),
        // Without it such a name leads where the next entry says, which counts when that is another place.
        (
            r#"{"name": "kit", "exports": {"./*": "./src/*.js", "./icons/*.js": "./other/*.js",
                "./parts/*.js": "./src/parts/*.js"}}"#,
            &[
                "kit/src/icons/home.js",
                "kit/other/home.js",
                "kit/src/parts/a.js",
            ],
            &[
                ("kit/icons/home", "UnresolvedName"),
                ("kit/parts/a", "Proven kit/src/parts/a.js"),
            ],
            &[],
        ),
        // However many entries speak of the same names, they agree when all lead to one place.
        (
            r#"{"name": "kit", "exports": {"./*": "./src/*.js", "./*.js": "./src/*.js",
                "./*.mjs": "./src/*.js", "./parts/*.cjs": "./src/parts/*.js"}}"#,
            &["kit/src/home.js", "kit/src/parts/a.js"],
            &[
                ("kit/home", "Proven kit/src/home.js"),
                ("kit/parts/a", "Proven kit/src/parts/a.js"),
            ],
            &[],
        ),
        // A place that is gone, or none at all, is another place.
        (
            r#"{"name": "kit", "exports": {
                "./home": "./gone/home.js", "./home.js": "./src/home.js",
                "./parts/*": null, "./parts/*.js": "./src/parts/*.js"}}"#,
            &["kit/src/home.js", "kit/src/parts/a.js"],
            &[
                ("kit/home", "UnresolvedName"),
                ("kit/parts/a", "UnresolvedName"),
            ],
            &["UnresolvedName kit/package.json:2 ./gone/home.js"],
        ),
        // An entry for one name does not speak of it with the ending that a pattern around it has. The
        // pattern counts only where something stands, and never against one for all names behind a
        // longer beginning.
        (
            r#"{"name": "kit", "exports": {"./*.js": "./src/*.js", "./home": "./other/home.js",
                "./button": "./src/button.js", "./plain": "./other/plain.js",
                "./parts/*": "./other/parts/*"}}"#,
            &[
                "kit/src/home.js",
                "kit/other/home.js",
                "kit/src/button.js",
                "kit/other/plain.js",
                "kit/src/parts/a.js",
                "kit/other/parts/a.js",
            ],
            &[
                ("kit/home.js", "UnresolvedName"),
                ("kit/button.js", "Proven kit/src/button.js"),
                ("kit/plain", "Proven kit/other/plain.js"),
                ("kit/parts/a.js", "Proven kit/other/parts/a.js"),
            ],
            &[],
        ),
        // A pattern without an ending takes a name also when it is written with one, and what it leads to
        // then has that ending.
        (
            r#"{"name": "kit", "exports": {"./*": "./src/*", "./home": "./other/home.js",
                "./button": "./src/button.js", "./parts/*": "./src/parts/*.js",
                "./parts/a": "./other/a.js"}}"#,
            &[
                "kit/src/home.js",
                "kit/other/home.js",
                "kit/src/button.js",
                "kit/src/parts/a.js",
                "kit/other/a.js",
            ],
            &[
                ("kit/home.js", "UnresolvedName"),
                ("kit/button", "Proven kit/src/button.js"),
                ("kit/parts/a", "Proven kit/other/a.js"),
            ],
            &[],
        ),
        // Nothing is left for it to take when each file of that name has an entry of its own for it.
        (
            r#"{"name": "kit", "exports": {"./*": "./src/*", "./home": "./other/home.js",
                "./home.js": "./other/home.js"}}"#,
            &["kit/src/home.js", "kit/other/home.js"],
            &[
                ("kit/home", "Proven kit/other/home.js"),
                ("kit/home.js", "Proven kit/other/home.js"),
            ],
            &[],
        ),
        // The first file of a directory has the name of the directory only while no ending is written.
        (
            r#"{"name": "kit", "exports": {"./*": "./*", "./button": "./src/button.js",
                "./made/*.mjs": "./src/*.mjs"}}"#,
            &["kit/button/index.js", "kit/src/button.js", "kit/src/a.mjs"],
            &[("kit/button", "Proven kit/src/button.js")],
            &[],
        ),
        // Of two patterns around a name the one with the longer beginning takes it, whether or not it has
        // an ending.
        (
            r#"{"name": "kit", "exports": {"./*.mjs": "./src/*.mjs", "./parts/*": "./lib/parts/*",
                "./parts/home.js": "./lib/parts/home.js"}}"#,
            &["kit/src/parts/home.mjs", "kit/lib/parts/home.js"],
            &[("kit/parts/home.js", "Proven kit/lib/parts/home.js")],
            &[],
        ),
        (
            r#"{"name": "kit", "exports": {"./*.js": "./src/*.js", "./parts/*": "./lib/parts/*",
                "./parts/home": "./lib/parts/home.js"}}"#,
            &["kit/src/parts/home.js", "kit/lib/parts/home.js"],
            &[("kit/parts/home", "Proven kit/lib/parts/home.js")],
            &[],
        ),
        // One that closes what it describes says nothing of the names beside these.
        (
            r#"{"name": "kit", "exports": {"./*": "./src/*.js", "./deep/*-icon": null}}"#,
            &["kit/src/deep/a.js", "kit/src/deep/home-icon.js"],
            &[
                ("kit/deep/a", "Proven kit/src/deep/a.js"),
                ("kit/deep/home-icon", "UnresolvedName"),
            ],
            &["NamesUnread kit/package.json:1 ./deep/*-icon"],
        ),
        // Without `exports` a name is the path of a file.
        (
            r#"{"name": "kit", "main": "src/index.js"}"#,
            &["kit/src/index.js", "kit/src/button.js", "kit/button.js"],
            &[
                ("kit", "Proven kit/src/index.js"),
                ("kit/button.js", "Proven kit/button.js"),
            ],
            &[],
        ),
        (
            r#"{"name": "kit", "main": "src/index.js"}"#,
            &["kit/src/index.js", "kit/src/button.js"],
            &[("kit/button", "UnresolvedName")],
            &[],
        ),
        // What the configuration of a package says of names holds for its own files.
        (
            r#"{"name": "kit"}"#,
            &["kit/tsconfig.json", "kit/src/button.ts"],
            &[("kit/button", "UnresolvedName")],
            &[],
        ),
    ];
    let mut wrong = Vec::new();
    for (manifest, others, names, unread) in cases {
        // Of these others only a configuration is read as it is written here.
        let config = r#"{"compilerOptions": {"baseUrl": "src"}}"#;
        let mut files = vec![("app/package.json", app), ("kit/package.json", manifest)];
        files.extend(others.iter().map(|file| (*file, config)));
        assert_eq!(gaps(&npm(&files)), unread, "{manifest}");
        for (name, expected) in names {
            let led = made_in(&files, "app/a.ts", name);
            if led != [*expected] {
                wrong.push(format!(
                    "{name} leads to {led:?}, not {expected}: {manifest}"
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

#[test]
fn a_package_is_imported_by_its_name_from_the_files_that_its_manifest_names() {
    for (manifest, files, expected, missing) in [
        (r#"{"name": "post"}"#, vec![], vec!["post/** -> lib"], None),
        (
            r#"{"name": "post", "main": "./src/main.js"}"#,
            vec!["lib/src/main.ts"],
            vec!["post -> lib/src/main", "post/** -> lib"],
            None,
        ),
        (
            r#"{"name": "@acme/post", "types": "src/index.d.ts"}"#,
            vec!["lib/src/index.d.ts"],
            vec!["@acme/post -> lib/src", "@acme/post/** -> lib"],
            None,
        ),
        // What a build writes stands for the source that it is made of.
        (
            r#"{"name": "post", "main": "dist/index.js"}"#,
            vec!["lib/src/index.ts"],
            vec!["post -> lib/src", "post/** -> lib"],
            None,
        ),
        (
            r#"{"name": "post", "exports": "./send.js", "main": "gone.js"}"#,
            vec!["lib/send.js"],
            vec!["post -> lib/send", "post/** -> nowhere"],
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
                "post/parts/* -> lib/src/parts",
                "post/package.json/** -> nowhere",
                "post/closed/** -> nowhere",
                "post/** -> nowhere",
            ],
            None,
        ),
        // What such a pattern stands for is not known, which the gap says of the names there.
        (
            r#"{"name": "post", "exports": {
                ".": "./send.js", "./icons/*-icon": "./src/*.ts"}}"#,
            vec!["lib/send.js", "lib/src/home.ts"],
            vec![
                "post -> lib/send",
                "post/icons/** -> nowhere",
                "post/** -> nowhere",
            ],
            Some("NamesUnread lib/package.json:2 ./icons/*-icon"),
        ),
        (
            r#"{"name": "post", "main": "gone.js"}"#,
            vec![],
            vec!["post/** -> lib"],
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
            "shop/** -> web",
            "@/* -> web/src, for its own files",
            "@/* -> web/made, for its own files",
            "@post -> web/src/post, for its own files",
            "~/** -> nowhere, for its own files",
            "/** -> web/src, for its own files",
        ]
    );
    assert_eq!(
        gaps(&report),
        [
            "NamesUnread web/tsconfig.json:8 *.css",
            "UnresolvedName web/tsconfig.json:9 gone/*",
        ]
    );
}

#[test]
fn an_alias_of_one_name_and_one_of_all_names_behind_it_each_lead_to_their_own_place() {
    let config = r#"{"compilerOptions": {"paths": {
        "@lib": ["lib/index.ts"], "@lib/*": ["src/*"], "@one": ["one/index.ts"],
        "@lib/util": ["lib/util.ts"], "@lib/deep/util": ["lib/util.ts"]}}}"#;
    let files = [
        ("package.json", r#"{"name": "shop"}"#),
        ("tsconfig.json", config),
        ("lib/index.ts", ""),
        ("lib/util.ts", ""),
        ("src/index.ts", ""),
        ("src/util.ts", ""),
        ("src/other.ts", ""),
        ("src/deep/util.ts", ""),
        ("one/index.ts", ""),
        ("one/util.ts", ""),
    ];
    let names = [
        "@lib",
        "@lib/other",
        "@lib/util",
        "@lib/util.js",
        "@lib/deep/util.js",
        "@one",
        "@one/util",
    ];
    let led = names.map(|name| {
        let led = made_in(&files, "use.ts", name);
        format!("{name}: {}", led.join(", "))
    });
    assert_eq!(
        led,
        [
            "@lib: Proven lib/index.ts",
            "@lib/other: Proven src/other.ts",
            "@lib/util: Proven lib/util.ts",
            // The name of a package may end like that of a file, so that it is looked for as both.
            "@lib/util.js: Possible lib/util.ts, Possible src/util.ts",
            "@lib/deep/util.js: UnresolvedName",
            "@one: Proven one/index.ts",
            "@one/util: UnresolvedName",
        ]
    );
}

#[test]
fn a_name_that_an_alias_speaks_of_is_not_looked_for_where_something_else_points() {
    let files = [
        "src/a.ts",
        "src/gen/index.ts",
        "src/gen/client.ts",
        "src/gen-client.ts",
        "src/post.ts",
        "src/post/a.ts",
        "src/post/a-gen.ts",
    ];
    // The options of a configuration, where each name leads, and the gap of the alias.
    let cases: [(&str, Leading<'_>, &str); 9] = [
        (
            r#""paths": {"@/gen/*": ["./made/*"], "@/*": ["./src/*"]}"#,
            &[
                ("@/gen/client", "UnresolvedName"),
                ("@/gen", "Proven src/gen/index.ts"),
                ("@/a", "Proven src/a.ts"),
            ],
            "UnresolvedName tsconfig.json:1 ./made/*",
        ),
        (
            r#""paths": {"@/post": ["./made/post.ts"], "@/*": ["./src/*"]}"#,
            &[
                ("@/post", "UnresolvedName"),
                ("@/post/a", "Proven src/post/a.ts"),
            ],
            "UnresolvedName tsconfig.json:1 ./made/post.ts",
        ),
        (
            r#""paths": {"@/gen-*": ["./made/*"], "@/*": ["./src/*"]}"#,
            &[
                ("@/gen-client", "UnresolvedName"),
                ("@/a", "Proven src/a.ts"),
            ],
            "NamesUnread tsconfig.json:1 @/gen-*",
        ),
        // A name that could be that of a package may be written with the ending of its file.
        (
            r#""paths": {"@app/gen-*": ["./made/*"], "@app/*": ["./src/*"]}"#,
            &[
                ("@app/gen-client", "UnresolvedName"),
                ("@app/gen-client.js", "UnresolvedName"),
                ("@app/gen-client.ts", "UnresolvedName"),
                ("@app/a.js", "Proven src/a.ts"),
            ],
            "NamesUnread tsconfig.json:1 @app/gen-*",
        ),
        (
            r#""baseUrl": "src", "paths": {"gen-*": ["../made/*"]}"#,
            &[
                ("gen-client.js", "UnresolvedName"),
                ("a.js", "Proven src/a.ts"),
            ],
            "NamesUnread tsconfig.json:1 gen-*",
        ),
        // An alias whose own beginning is longer says more of a name.
        (
            r#""paths": {"@/*-gen": ["./made/*"], "@/post/*": ["./src/post/*"], "@/*": ["./src/*"]}"#,
            &[("@/post/a-gen", "Proven src/post/a-gen.ts")],
            "NamesUnread tsconfig.json:1 @/*-gen",
        ),
        // One with an ending behind its own names does so only of a name that is written with it.
        (
            r#""paths": {"@/*-gen": ["./made/*"], "@/post/*.js": ["./src/post/*"], "@/*": ["./src/*"]}"#,
            &[("@/post/a-gen", "UnresolvedName")],
            "NamesUnread tsconfig.json:1 @/*-gen",
        ),
        // The directory from which names are counted is for those that no alias speaks of.
        (
            r#""baseUrl": "src", "paths": {"gen/*": ["../made/*"]}"#,
            &[
                ("gen/client", "UnresolvedName"),
                ("gen", "Proven src/gen/index.ts"),
                ("a", "Proven src/a.ts"),
            ],
            "UnresolvedName tsconfig.json:1 ../made/*",
        ),
        (
            r#""baseUrl": "src", "paths": {"*": ["../made/*"]}"#,
            &[("a", "UnresolvedName")],
            "UnresolvedName tsconfig.json:1 ../made/*",
        ),
    ];
    let mut wrong = Vec::new();
    for (options, names, gap) in cases {
        let config = format!(r#"{{"compilerOptions": {{{options}}}}}"#);
        let mut all = vec![
            ("package.json", r#"{"name": "shop"}"#),
            ("tsconfig.json", config.as_str()),
        ];
        all.extend(files.iter().map(|file| (*file, "")));
        assert_eq!(gaps(&npm(&all)), [gap], "{options}");
        for (name, expected) in names {
            let led = made_in(&all, "use.ts", name);
            if led != [*expected] {
                wrong.push(format!(
                    "{name} leads to {led:?}, not {expected}: {options}"
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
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
        &["a/** -> a", "@/* -> shared, for its own files"],
        &["b/** -> b", "@/* -> shared, for its own files"],
        &["c/** -> c", "@/* -> c/own, for its own files"],
        &["d/** -> d"],
        &["e/** -> e"],
    ];
    assert_eq!(told, expected);
    assert_eq!(gaps(&report), ["NamesUnread e/tsconfig.json:1 ./gone.json"]);
}

#[test]
fn a_configuration_says_that_names_are_not_understood_in_those_it_extends() {
    let unread = r#"{"compilerOptions": {"paths": {"@/m*l": ["./mail/*"]}}}"#;
    let broken = "[]";
    let between = r#"{"extends": "./tsconfig.base.json"}"#;
    let (beside, above) = ("config/tsconfig.base.json", "tsconfig.base.json");
    // What the configuration of the package extends, the last file of the chain with its text, and
    // the gaps.
    let cases: [(&str, &str, &str, &[&str]); 6] = [
        (
            "../config/tsconfig.base.json",
            beside,
            broken,
            &[
                "GrammarError config/tsconfig.base.json:1 the file holds no JSON object",
                "NamesUnread web/tsconfig.json:1 ../config/tsconfig.base.json",
            ],
        ),
        (
            "../config/tsconfig.base.json",
            beside,
            unread,
            &[
                "NamesUnread config/tsconfig.base.json:1 @/m*l",
                "NamesUnread web/tsconfig.json:1 ../config/tsconfig.base.json",
            ],
        ),
        (
            "../config/tsconfig.between.json",
            beside,
            broken,
            &[
                "GrammarError config/tsconfig.base.json:1 the file holds no JSON object",
                "NamesUnread config/tsconfig.between.json:1 ./tsconfig.base.json",
                "NamesUnread web/tsconfig.json:1 ../config/tsconfig.between.json",
            ],
        ),
        (
            "../config/tsconfig.between.json",
            beside,
            unread,
            &[
                "NamesUnread config/tsconfig.base.json:1 @/m*l",
                "NamesUnread web/tsconfig.json:1 ../config/tsconfig.between.json",
            ],
        ),
        // That a file is broken does not say of names that they are not understood.
        (
            "../tsconfig.base.json",
            above,
            broken,
            &[
                "GrammarError tsconfig.base.json:1 the file holds no JSON object",
                "NamesUnread web/tsconfig.json:1 ../tsconfig.base.json",
            ],
        ),
        // The gap of a directory above holds for the files of the package as well.
        (
            "../tsconfig.base.json",
            above,
            unread,
            &["NamesUnread tsconfig.base.json:1 @/m*l"],
        ),
    ];
    let mut wrong = Vec::new();
    for (extended, last, text, expected) in cases {
        let config = format!(r#"{{"extends": "{extended}"}}"#);
        let told = gaps(&npm(&[
            ("web/package.json", r#"{"name": "shop"}"#),
            ("web/tsconfig.json", &config),
            ("config/tsconfig.between.json", between),
            (last, text),
        ]));
        if told != expected {
            wrong.push(format!("{extended} to {text}: {told:?}, not {expected:?}"));
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

#[test]
fn a_configuration_extends_the_one_of_a_package_that_stands_in_the_repository() {
    let together = r#"{"workspaces": ["*"]}"#;
    let whole = r#"{"compilerOptions": {"paths": {"@/*": ["../whole/*"]}}}"#;
    let base = r#"{"compilerOptions": {"paths": {"@/*": ["../base/*"]}}}"#;
    // The manifest around the packages, what that of the extended one says besides its name, the
    // name that is extended, and where the alias leads; nowhere when it is not understood.
    for (around, says, extended, leads) in [
        (together, "", "@acme/config", Some("whole")),
        (together, "", "@acme/config/tsconfig.base", Some("base")),
        (
            together,
            r#", "tsconfig": "./tsconfig.base.json""#,
            "@acme/config",
            Some("base"),
        ),
        (
            together,
            r#", "exports": {"./strict": "./tsconfig.base.json"}"#,
            "@acme/config/strict",
            Some("base"),
        ),
        (
            together,
            r#", "exports": {"./*": "./*"}"#,
            "@acme/config/tsconfig.base.json",
            None,
        ),
        (together, "", "@acme/config/gone.json", None),
        // The name may be that of another package, which is not here.
        ("{}", "", "@acme/config", None),
    ] {
        let config = format!(r#"{{"name": "@acme/config"{says}}}"#);
        let own = format!(r#"{{"extends": "{extended}"}}"#);
        let report = npm(&[
            ("package.json", around),
            ("config/package.json", &config),
            ("config/tsconfig.json", whole),
            ("config/tsconfig.base.json", base),
            ("shop/package.json", r#"{"name": "shop"}"#),
            ("shop/tsconfig.json", &own),
            ("whole/a.ts", ""),
            ("base/a.ts", ""),
        ]);
        let mut expected = vec!["shop/** -> shop".to_owned()];
        expected.extend(leads.map(|own| format!("@/* -> {own}, for its own files")));
        assert_eq!(
            roots(package(&report, "shop")),
            expected,
            "{extended}{says}"
        );
        let gap = format!("NamesUnread shop/tsconfig.json:1 {extended}");
        let missing: Vec<String> = leads.is_none().then_some(gap).into_iter().collect();
        assert_eq!(gaps(&report), missing, "{extended}{says}");
    }
}

#[test]
fn the_package_that_is_extended_is_the_one_that_the_manifest_means_by_its_name() {
    for (needed, extended, leads) in [
        ("npm:@acme/config@1.0.0", "settled", Some("whole")),
        // Another package under the name of one that stands here.
        ("npm:strict-settings@1.0.0", "@acme/config", None),
    ] {
        let own = format!(r#"{{"name": "shop", "devDependencies": {{"{extended}": "{needed}"}}}}"#);
        let extends = format!(r#"{{"extends": "{extended}"}}"#);
        let report = npm(&[
            ("package.json", r#"{"workspaces": ["*"]}"#),
            ("config/package.json", r#"{"name": "@acme/config"}"#),
            (
                "config/tsconfig.json",
                r#"{"compilerOptions": {"paths": {"@/*": ["../whole/*"]}}}"#,
            ),
            ("shop/package.json", &own),
            ("shop/tsconfig.json", &extends),
            ("whole/a.ts", ""),
        ]);
        let mut expected = vec!["shop/** -> shop".to_owned()];
        expected.extend(leads.map(|own| format!("@/* -> {own}, for its own files")));
        assert_eq!(roots(package(&report, "shop")), expected, "{needed}");
        assert_eq!(gaps(&report), [""; 0], "{needed}");
    }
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
        [
            "shop/** -> .",
            "@/** -> nowhere, for its own files",
            "post/* -> page/src, for its own files",
        ]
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
fn a_member_that_is_not_found_by_what_lists_it_leaves_a_gap() {
    let root = r#"{"workspaces": [
        "packages/mail",
        "packages/gone",
        "!packages/old",
        "none/*",
        "tools/{lint,pack}"]}"#;
    let report = npm(&[
        ("package.json", root),
        ("packages/mail/package.json", r#"{"name": "mail"}"#),
        ("tools/lint/package.json", r#"{"name": "lint"}"#),
    ]);
    assert_eq!(
        gaps(&report),
        [
            "UnresolvedName package.json:3 packages/gone",
            "NamesUnread package.json:6 tools/{lint,pack}",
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
fn a_mark_of_the_byte_order_before_a_text_hides_nothing_of_it() {
    let manifest = "\u{feff}{\"name\": \"shop\", \"dependencies\": {\"mail\": \"1\"}}";
    let config = "\u{feff}{\"compilerOptions\": {\"paths\": {\"@/*\": [\"src/*\"]}}}";
    let reports = [
        (
            "package-lock.json",
            "\u{feff}{\"lockfileVersion\": 3, \"packages\": {\"node_modules/mail\": {\"version\": \"1.2.0\"}}}",
        ),
        (
            "pnpm-lock.yaml",
            "\u{feff}lockfileVersion: '9.0'\n\npackages:\n\n  mail@1.2.0:\n    dev: false\n",
        ),
        (
            "yarn.lock",
            "\u{feff}# yarn lockfile v1\n\n\nmail@1:\n  version \"1.2.0\"\n",
        ),
    ]
    .map(|(lock, text)| {
        npm(&[
            ("package.json", manifest),
            ("tsconfig.json", config),
            ("src/a.ts", ""),
            (lock, text),
        ])
    });
    let unread: Vec<_> = reports.iter().flat_map(gaps).collect();
    assert_eq!(unread, [""; 0]);
    for report in &reports {
        let shop = package(report, "shop");
        assert_eq!(
            roots(shop),
            ["shop/** -> .", "@/* -> src, for its own files"]
        );
        let mail = dependency(shop, "mail");
        assert_eq!(mail.locked, ["1.2.0"]);
        // The places are those in the file, of which the mark is a part.
        let span = mail.site.unwrap().span;
        let written = manifest.get(span.start as usize..span.end as usize);
        assert_eq!(written, Some("\"mail\""));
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
