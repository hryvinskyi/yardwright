//! A view that was brought up to date step by step, with what was resolved before still kept, is the
//! view that a new cache would hold.

use std::fmt::Write as _;
use std::path::Path;

use serde_json::json;
use yw_code_engine::Engine;
use yw_code_graph::{Graph, View};
use yw_code_languages::Languages;
use yw_code_model::digest::Digest;
use yw_code_model::gaps::StopReason;
use yw_code_model::names::RepositoryId;
use yw_code_model::reader::{Budget, GapScope, GraphReader, ReferenceId, SymbolId};
use yw_code_model::snapshot::{Revision, Shelf};
use yw_code_store::{Purpose, Reader, Store, ViewKey, ViewName};

use crate::support::Checkout;

/// The files of four languages, each with a definition, a contract, what fulfils it and a caller, and a
/// document whose operation has the name of what some of the steps declare.
const FILES: [(&str, &str); 15] = [
    ("Cargo.toml", "[workspace]\nmembers = [\"app\", \"post\"]\n"),
    (
        "app/Cargo.toml",
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[dependencies]\npost = { path = \"../post\" }\n",
    ),
    (
        "app/src/lib.rs",
        "use post::{Letter, Port, send as deliver};\npub fn run(port: &dyn Port) { deliver(); port.carry(); Letter.carry(); lost(); }\n",
    ),
    (
        "post/Cargo.toml",
        "[package]\nname = \"post\"\nversion = \"0.1.0\"\n",
    ),
    (
        "post/src/lib.rs",
        "pub trait Port { fn carry(&self); }\npub struct Letter;\nimpl Port for Letter { fn carry(&self) { send(); } }\npub fn send() {}\n",
    ),
    (
        "composer.json",
        r#"{"name": "acme/shop", "autoload": {"psr-4": {"Acme\\": "php/"}}}"#,
    ),
    (
        "php/Port.php",
        "<?php\nnamespace Acme;\ninterface Port { public function carry(): void; }\n",
    ),
    (
        "php/Letter.php",
        "<?php\nnamespace Acme;\nclass Letter implements Port { public function carry(): void {} }\n",
    ),
    (
        "php/App.php",
        "<?php\nnamespace Acme;\nclass App {\n    public function port(): Port { return new Letter(); }\n    public function run($any): void { $this->port()->carry(); $any->carry(); }\n}\n",
    ),
    (
        "tsconfig.json",
        r#"{"compilerOptions": {"baseUrl": ".", "paths": {"@/*": ["web/*"]}}}"#,
    ),
    (
        "web/post.ts",
        "export interface Port { carry(): void }\nexport class Letter implements Port { carry(): void {} }\nexport function send(): Port { return new Letter(); }\n",
    ),
    (
        "web/app.ts",
        "import { send } from '@/post';\nexport function run(): void { send().carry(); lost(); }\n",
    ),
    (
        "tools/post.js",
        "export function send() {}\nexport const close = () => send();\n",
    ),
    (
        "tools/run.js",
        "import { send as deliver } from './post.js';\nexport function run(any) { deliver(); any[deliver.name](); }\n",
    ),
    (
        "openapi.yaml",
        "openapi: 3.0.0\ninfo: {title: Post, version: 1}\npaths:\n  /lost: {get: {operationId: lost}}\n",
    ),
];

/// A step: what it is called, and what is another text now. A file without a text is gone.
type Step<'a> = (&'a str, &'a [(&'a str, Option<&'a str>)]);

const STEPS: [Step<'_>; 7] = [
    (
        "a changed signature",
        &[
            (
                "post/src/lib.rs",
                Some(
                    "pub trait Port { fn carry(&self); }\npub struct Letter;\nimpl Port for Letter { fn carry(&self) { send(1); } }\npub fn send(to: u8) -> Letter { Letter }\n",
                ),
            ),
            (
                "php/App.php",
                Some(
                    "<?php\nnamespace Acme;\nclass App {\n    public function port(): Letter { return new Letter(); }\n    public function run($any): void { $this->port()->carry(); $any->carry(); }\n}\n",
                ),
            ),
            (
                "web/post.ts",
                Some(
                    "export interface Port { carry(): void }\nexport class Letter implements Port { carry(): void {} }\nexport function send(): Letter { return new Letter(); }\n",
                ),
            ),
            (
                "tools/post.js",
                Some("export function send(to) {}\nexport const close = () => send();\n"),
            ),
        ],
    ),
    (
        "a reformatting",
        &[
            (
                "post/src/lib.rs",
                Some(
                    "// What carries.\npub trait Port {\n    fn carry(&self);\n}\npub struct Letter;\nimpl Port for Letter {\n    fn carry(&self) {\n        send(1);\n    }\n}\npub fn send(to: u8) -> Letter {\n    Letter\n}\n",
                ),
            ),
            (
                "php/Letter.php",
                Some(
                    "<?php\n\nnamespace Acme;\n\nclass Letter implements Port\n{\n    public function carry(): void\n    {\n    }\n}\n",
                ),
            ),
            (
                "tools/post.js",
                Some("export function send(to) {\n}\n\nexport const close = () => send();\n"),
            ),
        ],
    ),
    (
        "a second declaration of a name",
        &[
            (
                "app/src/lib.rs",
                Some(
                    "use post::{Letter, Port, send as deliver};\npub fn run(port: &dyn Port) { deliver(); port.carry(); Letter.carry(); lost(); }\npub fn lost() {}\n",
                ),
            ),
            (
                "web/more.ts",
                Some("export function lost(): void {}\nexport function send(): void {}\n"),
            ),
            (
                "php/Other/Letter.php",
                Some(
                    "<?php\nnamespace Acme\\Other;\nclass Letter { public function carry(): void {} }\n",
                ),
            ),
        ],
    ),
    (
        "a new implementation",
        &[
            (
                "post/src/parcel.rs",
                Some("pub struct Parcel;\nimpl crate::Port for Parcel { fn carry(&self) {} }\n"),
            ),
            (
                "post/src/lib.rs",
                Some(
                    "pub mod parcel;\npub trait Port { fn carry(&self); }\npub struct Letter;\nimpl Port for Letter { fn carry(&self) { send(1); } }\npub fn send(to: u8) -> Letter { Letter }\n",
                ),
            ),
            (
                "php/Parcel.php",
                Some(
                    "<?php\nnamespace Acme;\nclass Parcel extends Letter { public function carry(): void {} }\n",
                ),
            ),
            (
                "web/parcel.ts",
                Some(
                    "import type { Port } from './post';\nexport class Parcel implements Port { carry(): void {} }\n",
                ),
            ),
        ],
    ),
    (
        "a removal",
        &[
            ("php/Letter.php", None),
            ("web/more.ts", None),
            (
                "post/src/lib.rs",
                Some(
                    "pub mod parcel;\npub trait Port { fn carry(&self); }\npub struct Letter;\nimpl Port for Letter { fn carry(&self) {} }\n",
                ),
            ),
            (
                "tools/post.js",
                Some("export const close = () => send();\n"),
            ),
        ],
    ),
    (
        "a rename",
        &[
            ("tools/post.js", None),
            (
                "tools/mail.js",
                Some("export function send() {}\nexport const close = () => send();\n"),
            ),
            (
                "tools/run.js",
                Some(
                    "import { send as deliver } from './mail.js';\nexport function run(any) { deliver(); any[deliver.name](); }\n",
                ),
            ),
            (
                "post/src/lib.rs",
                Some(
                    "pub mod parcel;\npub trait Port { fn carry(&self); }\npub struct Letter;\nimpl Port for Letter { fn carry(&self) {} }\npub fn deliver() {}\n",
                ),
            ),
            (
                "app/src/lib.rs",
                Some(
                    "use post::{Letter, Port, deliver};\npub fn run(port: &dyn Port) { deliver(); port.carry(); Letter.carry(); lost(); }\npub fn lost() {}\n",
                ),
            ),
            (
                "php/Port.php",
                Some("<?php\nnamespace Acme;\ninterface Port { public function bring(): void; }\n"),
            ),
        ],
    ),
    (
        "a changed manifest",
        &[
            (
                "app/Cargo.toml",
                Some("[package]\nname = \"app\"\nversion = \"0.1.0\"\n"),
            ),
            (
                "composer.json",
                Some(r#"{"name": "acme/shop", "autoload": {"psr-4": {"Acme\\": "elsewhere/"}}}"#),
            ),
            (
                "tsconfig.json",
                Some(r#"{"compilerOptions": {"baseUrl": "."}}"#),
            ),
        ],
    ),
];

struct Unlimited;

impl Budget for Unlimited {
    fn stop(&self) -> Option<StopReason> {
        None
    }
}

/// Everything that a view holds, as lines, with where each of its references leads.
struct Whole {
    told: String,
    /// How many of the resolutions were kept from an earlier look.
    kept: usize,
}

/// Looks at everything that a cache holds of a view, and keeps what had to be resolved.
fn look(cache: &Path, name: &ViewName) -> Whole {
    let mut files = std::fs::read_dir(cache)
        .unwrap()
        .map(|one| one.unwrap().path());
    let file = files
        .find(|path| path.extension().is_some_and(|ending| ending == "sqlite3"))
        .unwrap();
    let store = Store::open(&file, Purpose::Machine).unwrap();
    let shelf = Shelf {
        project: "local".into(),
        repository: RepositoryId::parse("local").unwrap(),
    };
    let key = ViewKey {
        shelf,
        name: name.clone(),
    };
    let reader = store.reader(&key).unwrap();
    let whole = whole(&reader);
    reader.finish().unwrap();
    whole
}

fn whole(reader: &Reader) -> Whole {
    let engine = Engine::new(reader, &Unlimited);
    let address = |id: SymbolId| {
        let row = reader.declaration(id).unwrap().unwrap();
        let at = row.declaration.site.span.start;
        format!("{}#{}@{at}", row.file.path, row.qualified)
    };
    let (mut told, mut kept) = (String::new(), 0);
    writeln!(told, "snapshot {}", reader.version().snapshot).unwrap();
    writeln!(told, "{:?}", reader.coverage().unwrap()).unwrap();
    writeln!(told, "{:?}", reader.packages().unwrap()).unwrap();
    writeln!(told, "{:?}", reader.interfaces().unwrap()).unwrap();
    for gap in reader.gaps(GapScope::Everything, usize::MAX).unwrap() {
        writeln!(told, "gap {gap:?}").unwrap();
    }
    for row in reader.files(None, usize::MAX).unwrap().rows {
        let file = &row.file;
        writeln!(told, "file {} {} {}", file.path, file.language, row.facts).unwrap();
        let facts = reader.facts(file.id).unwrap().unwrap();
        for declaration in &facts.declarations {
            let id = SymbolId {
                file: file.id,
                local: declaration.id,
            };
            let kind = declaration.kind.words();
            writeln!(told, "  {kind} {}", address(id)).unwrap();
        }
        for reference in &facts.references {
            let id = ReferenceId {
                file: file.id,
                local: reference.id,
            };
            kept += usize::from(reader.resolved(id).unwrap().is_some());
            let resolution = engine.target_of(id).unwrap();
            let (name, at) = (&reference.name, reference.site.span.start);
            writeln!(told, "  {:?} {name}@{at}", reference.role).unwrap();
            for target in &resolution.targets {
                let (symbol, evidence) = (address(target.symbol), &target.evidence);
                writeln!(told, "    {:?} {symbol} {evidence:?}", target.confidence).unwrap();
            }
            writeln!(told, "    {:?} {:?}", resolution.outside, resolution.gaps).unwrap();
        }
    }
    Whole { told, kept }
}

/// The first line in which two texts differ, which is easier to read than both.
fn assert_same(warm: &str, anew: &str, step: &str) {
    for (warm, anew) in warm.lines().zip(anew.lines()) {
        assert_eq!(warm, anew, "{step}");
    }
    assert_eq!(warm.lines().count(), anew.lines().count(), "{step}");
}

#[test]
fn synchronised_equals_rebuilt() {
    let checkout = Checkout::of(&FILES);
    let anew = |step: usize| {
        let cache = checkout.temp.path().join(format!("anew-{step}"));
        let graph = Graph::open(&checkout.root, Some(&cache), Languages::standard()).unwrap();
        (cache, graph)
    };
    let working = |step: usize| {
        checkout.graph.synchronise(&View::Working).unwrap();
        let (cache, graph) = anew(step);
        graph.synchronise(&View::Working).unwrap();
        let warm = look(&checkout.cache(), &ViewName::Working);
        (warm, look(&cache, &ViewName::Working))
    };
    let (mut before, first) = working(0);
    assert_same(&before.told, &first.told, "the first build");
    for (at, (step, files)) in STEPS.iter().enumerate() {
        for (path, text) in *files {
            match text {
                Some(text) => checkout.write(path, text),
                None => checkout.remove(path),
            }
        }
        let (warm, cold) = working(at + 1);
        assert_same(&warm.told, &cold.told, step);
        assert_ne!(warm.told, before.told, "{step} changes nothing");
        assert!(
            warm.kept > 0,
            "{step}: nothing was kept, so nothing is proven"
        );
        assert_eq!(cold.kept, 0);
        before = warm;
    }

    // An artifact alone: the files stay, and the build says something else of them.
    let revision = checkout.commit();
    let name = ViewName::Revision(Revision::parse(&revision).unwrap());
    let import = |graph: &Graph, target: &str| {
        let (index, manifest) = artifact(&checkout, &revision, target);
        assert_eq!(graph.import_scip(&index, &manifest).unwrap().bindings, 1);
    };
    import(&checkout.graph, "tools/mail.js");
    let before = look(&checkout.cache(), &name);
    import(&checkout.graph, "web/post.ts");
    let warm = look(&checkout.cache(), &name);
    let (cache, graph) = anew(STEPS.len() + 1);
    import(&graph, "web/post.ts");
    let step = "a changed artifact";
    assert_same(&warm.told, &look(&cache, &name).told, step);
    assert_ne!(warm.told, before.told, "{step} changes nothing");
    assert!(
        warm.kept > 0,
        "{step}: nothing was kept, so nothing is proven"
    );
}

/// An index of the build `debug` that leads the call of `lost` in `web/app.ts` to the first `send` of a
/// file.
fn artifact(
    checkout: &Checkout,
    revision: &str,
    target: &str,
) -> (std::path::PathBuf, std::path::PathBuf) {
    let text = |path: &str| std::fs::read_to_string(checkout.root.join(path)).unwrap();
    let mut files = serde_json::Map::new();
    // The tool `x` of version `1`, and the root `file:///p`.
    let mut index = b"\x0a\x13\x12\x06\x0a\x01x\x12\x011\x1a\x09file:///p".to_vec();
    for (path, word, roles) in [("web/app.ts", "lost", 0), (target, "send", 1)] {
        let content = text(path);
        let mut lines = content.lines().enumerate();
        let (line, column) = lines
            .find_map(|(line, content)| content.find(word).map(|column| (line, column)))
            .unwrap();
        let [line, start, end] =
            [line, column, column + word.len()].map(|number| u8::try_from(number).unwrap());
        let mut occurrence = vec![0x0a, 3, line, start, end, 0x12, 1, b's'];
        occurrence.extend([0x18, roles]);
        let mut document = vec![0x0a, u8::try_from(path.len()).unwrap()];
        document.extend(path.as_bytes());
        document.extend([0x12, u8::try_from(occurrence.len()).unwrap()]);
        document.extend(occurrence);
        document.extend([0x30, 1]);
        index.extend([0x12, u8::try_from(document.len()).unwrap()]);
        index.extend(document);
        files.insert(
            path.into(),
            json!(Digest::of(content.as_bytes()).to_string()),
        );
    }
    let manifest = json!({
        "revision": revision, "project_root": "file:///p", "build": "debug", "indexer": "x",
        "version": "1", "sha256": Digest::of(&index).to_string(), "files": files,
    });
    let place = |name: &str| checkout.temp.path().join(name);
    std::fs::write(place("index.scip"), index).unwrap();
    std::fs::write(place("manifest.json"), manifest.to_string()).unwrap();
    (place("index.scip"), place("manifest.json"))
}
