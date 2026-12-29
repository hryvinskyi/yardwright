//! Real checkouts, grammars and SQLite, including transitions that leave the caller untouched.
#![cfg(test)]
use prost::Message;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use tempfile::TempDir;
use yw_code_graph::{Anchor, Evidence, Graph, Limits, Neighborhood, Part, Verdict, View};

struct Checkout {
    temp: TempDir,
    root: PathBuf,
    graph: Graph,
}

impl Checkout {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("repo");
        fs::create_dir(&root).unwrap();
        let result = Command::new("git")
            .current_dir(&root)
            .args(["init", "-q"])
            .status()
            .unwrap();
        assert!(result.success());
        let graph = Graph::open(&root, &temp.path().join("state")).unwrap();
        Self { temp, root, graph }
    }
    fn git(&self, args: &[&str]) -> String {
        let out = Command::new("git")
            .current_dir(&self.root)
            .args([
                "-c",
                "user.name=Tester",
                "-c",
                "user.email=tests@example.com",
                "-c",
                "commit.gpgsign=false",
                "-c",
                "core.autocrlf=false",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{:?}: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap().trim().into()
    }
    fn write(&self, path: &str, text: &str) {
        let file = self.root.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap()
    }
    fn commit(&self) -> String {
        self.git(&["add", "."]);
        self.git(&["commit", "-m", "example"]);
        self.git(&["rev-parse", "HEAD"])
    }
    fn find(&self, key: &str) -> Neighborhood {
        self.graph
            .explore(&View::Working, key, Limits::default())
            .unwrap()
            .result
    }
}

#[test]
fn separates_function_values_from_calls_across_languages() {
    let c = Checkout::new();
    for (path, src) in [
        (
            "client.rs",
            "fn send() {} fn use_it(){ let saved = send; send(); }",
        ),
        (
            "client.ts",
            "function send() {} function use_it(){ const saved = send; send(); }",
        ),
        (
            "client.js",
            "function send() {} function use_it(){ const saved = send; send(); }",
        ),
        (
            "client.py",
            "def send(): pass\ndef use_it():\n    saved = send\n    send()\n",
        ),
        (
            "client.php",
            "<?php function send() {} function use_it() { $saved = send(...); send(); }",
        ),
    ] {
        c.write(path, src)
    }
    let result = c.find("send");
    assert_eq!(result.roots.len(), 5);
    assert!(result.ambiguous);
    for id in &result.roots {
        let edges = result
            .edges
            .iter()
            .filter(|e| e.to == *id)
            .collect::<Vec<_>>();
        let decl = &result.nodes[id];
        assert_eq!(edges.len(), 2, "{decl:?} {edges:?}");
        assert_eq!(
            edges.iter().filter(|e| e.kind == "may_call").count(),
            1,
            "{decl:?}"
        );
        assert_eq!(edges.iter().filter(|e| e.kind == "references").count(), 1);
        assert!(
            edges
                .iter()
                .all(|e| result.nodes[&e.from].language == decl.language)
        );
    }
}

#[test]
fn an_outgoing_edge_does_not_hide_a_later_path_back_to_callers() {
    let c = Checkout::new();
    c.write("src/lib.rs","fn send(){ record(); } fn retry(){ send(); } fn record(){ retry(); } fn start(){ record(); }");
    let report = c
        .graph
        .explore(
            &View::Working,
            "send",
            Limits {
                depth: 3,
                limit: 12,
            },
        )
        .unwrap();
    let g = report.result;
    assert!(g.edges.iter().any(|e| g.nodes[&e.from].name == "start"
        && g.nodes[&e.to].name == "record"
        && e.distance == 3));
    assert!(!g.truncated);
}

#[test]
fn rust_dispatch_retains_the_contract_and_separates_test_implementations() {
    let c = Checkout::new();
    c.write(
        "src/lib.rs",
        r#"
trait Transport { fn send(&self); }
struct Client;
impl Transport for Client { fn send(&self) {} }
#[cfg(test)]
mod tests {
    struct Mock;
    impl Transport for Mock { fn send(&self) {} }
}
struct Agent<'a> { program: &'a dyn Transport }
fn run(agent: Agent<'_>) { let worker = agent.program; worker.send(); }
fn direct(t: &dyn Transport) { t.send(); }
struct Other;
impl Other { fn send(&self){} }
fn unrelated(t: Other) { t.send(); }
"#,
    );
    let g = c.find("Who uses Transport::send?");
    assert_eq!(c.find("Transport::se*").roots, g.roots);
    assert_eq!(c.find("Transport::send Other::send").roots.len(), 2);
    assert_eq!(g.roots.len(), 1);
    let impls: Vec<_> = g
        .edges
        .iter()
        .filter(|e| e.kind == "implements")
        .map(|e| &g.nodes[&e.from])
        .collect();
    assert_eq!(impls.len(), 2);
    assert_eq!(impls.iter().filter(|s| s.test).count(), 1);
    for name in ["run", "direct"] {
        assert!(
            g.edges
                .iter()
                .any(|e| g.nodes[&e.from].name == name && e.evidence == "receiver_hint"),
            "{g:?}"
        );
    }
    assert!(g.nodes.values().all(|s| s.name != "unrelated"));
}

#[test]
fn php_promoted_property_and_method_have_separate_positions_and_consumers() {
    let c = Checkout::new();
    let code = "<?php\r\nclass Store {\r\n  function __construct(private array $items) {}\r\n  function items(): array { return $this->items; }\r\n}\r\nclass App {\r\n  function store(): Store { return new Store([]); }\r\n  function run() { $s = 'Привіт 🌍'; $this->store()->items(); $this->store()->items(); }\r\n}\r\n";
    c.write("app.php", code);
    let query = |line: usize, nth: usize| {
        let column = code
            .lines()
            .nth(line - 1)
            .unwrap()
            .match_indices("items")
            .nth(nth)
            .unwrap()
            .0
            + 1;
        c.find(&format!("app.php:{line}:{column}"))
    };
    let field = query(4, 1);
    assert_eq!(field.roots.len(), 1);
    assert_eq!(field.nodes[&field.roots[0]].kind, "field");
    assert!(
        !field
            .edges
            .iter()
            .any(|e| e.to == field.roots[0] && e.kind == "may_call")
    );
    let method = query(8, 1);
    assert_eq!(method.roots.len(), 1);
    assert_eq!(method.nodes[&method.roots[0]].kind, "method");
    let calls = method
        .edges
        .iter()
        .filter(|e| e.kind == "may_call" && e.to == method.roots[0])
        .collect::<Vec<_>>();
    assert_eq!(calls.len(), 2);
    assert_ne!(calls[0].start, calls[1].start);
    assert!(
        calls
            .iter()
            .all(|e| &code[e.start..e.end] == "items" && e.evidence == "receiver_hint")
    );
    assert_eq!(c.find("Store::items()").roots, method.roots);
}

#[test]
fn sync_refreshes_reverse_lookups_without_reparsing_the_caller() {
    let c = Checkout::new();
    c.write("caller.py", "def use(): return send()\n");
    assert!(c.find("send").roots.is_empty());
    assert_eq!(c.graph.index(&View::Working, false).unwrap().parsed, 0);
    c.write("a.py", "def send(): pass\n");
    let sync = c.graph.index(&View::Working, false).unwrap();
    assert_eq!((sync.parsed, sync.reused), (1, 1));
    assert_eq!(c.find("send").edges.len(), 1);
    c.write("b.py", "def send(): pass\n");
    let g = c.find("send");
    assert!(g.ambiguous);
    assert_eq!(g.edges.len(), 2);
    assert!(g.edges.iter().all(|e| e.evidence == "ambiguous"));
    fs::remove_file(c.root.join("a.py")).unwrap();
    assert_eq!(c.graph.index(&View::Working, false).unwrap().removed, 1);
    let warm = c.find("send");
    assert!(!warm.ambiguous);
    assert_eq!(warm.nodes[&warm.roots[0]].path, "b.py");
    assert_eq!(warm.edges[0].evidence, "syntax");
    c.graph.index(&View::Working, true).unwrap();
    let cold = c.find("send");
    assert_eq!(warm.edges[0].start, cold.edges[0].start);
    assert_eq!(warm.edges[0].evidence, cold.edges[0].evidence);
}

#[test]
fn each_git_view_has_its_own_manifest_and_impact_looks_up_deleted_callers() {
    let c = Checkout::new();
    c.write("lib.rs", "fn removed(){} fn changed(){}");
    c.write("caller.rs", "fn consume(){removed();changed();}");
    let base = c.commit();
    c.write("lib.rs", "fn staged(){} fn changed(x:u8){}");
    c.git(&["add", "lib.rs"]);
    c.write("lib.rs", "fn disk(){} fn changed(x:u8){}");
    let view = View::Revision(base.clone());
    for (v, key) in [
        (&View::Working, "disk"),
        (&View::Staged, "staged"),
        (&view, "removed"),
    ] {
        let g = c.graph.explore(v, key, Limits::default()).unwrap();
        assert_eq!(g.result.roots.len(), 1);
        assert!(c.graph.status(v).unwrap().current);
    }
    let report = c
        .graph
        .impact("HEAD", &View::Working, Limits::default())
        .unwrap();
    assert_eq!(report.changed_files, 1);
    assert_eq!(report.changes.len(), 3);
    for kind in ["signature", "added", "removed"] {
        assert!(report.changes.iter().any(|c| c.kind == kind));
    }
    let id = report
        .changes
        .iter()
        .find(|c| c.kind == "removed")
        .unwrap()
        .before
        .unwrap();
    assert!(
        report
            .before
            .edges
            .iter()
            .any(|e| e.to == id && report.before.nodes[&e.from].name == "consume")
    );
    assert!(c.find("removed").roots.is_empty());
    c.write("lib.rs", "fn changed_again() {}");
    assert!(!c.graph.status(&View::Working).unwrap().current);
    assert!(c.graph.status(&View::Staged).unwrap().current);
    assert!(
        c.graph
            .index(&View::Revision("invalid-revision".into()), false)
            .is_err()
    );
    assert!(c.graph.status(&view).unwrap().current);
    let kept = c.graph.prune(&view).unwrap();
    assert_eq!(kept.revision, base);
    assert!(c.graph.status(&view).unwrap().current);
    assert!(c.graph.status(&View::Working).unwrap().indexed.is_none());
    assert!(c.graph.status(&View::Staged).unwrap().indexed.is_none());
    assert!(!c.find("changed_again").roots.is_empty());
}

#[test]
fn a_cycle_and_a_popular_symbol_are_bounded() {
    let c = Checkout::new();
    c.write(
        "cycle.js",
        "function a(){b()} function b(){a()} function c(){a()}",
    );
    let g = c
        .graph
        .explore(
            &View::Working,
            "a",
            Limits {
                depth: 8,
                limit: 10,
            },
        )
        .unwrap()
        .result;
    assert_eq!(g.edges.len(), 3);
    let small = c
        .graph
        .explore(&View::Working, "a", Limits { depth: 8, limit: 1 })
        .unwrap()
        .result;
    assert_eq!(small.edges.len(), 1);
    assert!(small.truncated);
    let zero = c
        .graph
        .explore(&View::Working, "a", Limits { depth: 0, limit: 1 })
        .unwrap()
        .result;
    assert!(zero.edges.is_empty());
}

#[test]
fn census_omits_ignored_files_and_reports_incomplete_syntax_without_creating_state() {
    let c = Checkout::new();
    c.write(".gitignore", "hidden.py\n");
    for name in [
        "vendor/v.py",
        ".local/state.py",
        "hidden.py",
        "node_modules/p.py",
    ] {
        c.write(name, "def excluded(): pass")
    }
    c.write("broken.py", "def bad( :\n");
    #[cfg(unix)]
    {
        let outside = c.temp.path().join("outside.py");
        fs::write(&outside, "def excluded(): pass").unwrap();
        std::os::unix::fs::symlink(outside, c.root.join("link.py")).unwrap();
    }
    assert_eq!(
        c.graph.census(&View::Working).unwrap().languages["python"],
        1
    );
    assert!(!c.temp.path().join("state").exists());
    let g = c
        .graph
        .explore(&View::Working, "excluded", Limits::default())
        .unwrap();
    assert!(g.result.roots.is_empty());
    assert_eq!(g.index.issues["broken.py"], "syntax_error");
}

#[test]
fn limiting_a_diff_never_turns_an_edit_into_a_removal() {
    let c = Checkout::new();
    c.write("z.py", "def work(): return 1\n");
    c.commit();
    c.write("a.py", "def first(): pass\n");
    c.write("z.py", "def work(): return 2\n");
    let g = c
        .graph
        .impact("HEAD", &View::Working, Limits { depth: 1, limit: 1 })
        .unwrap();
    assert!(g.truncated);
    assert_eq!(g.changes.len(), 1);
    assert_eq!(g.changes[0].kind, "added");
    let full = c
        .graph
        .impact("HEAD", &View::Working, Limits::default())
        .unwrap();
    assert_eq!(full.changes[1].kind, "body");
    assert!(full.changes[1].before.is_some() && full.changes[1].after.is_some());
}

#[test]
fn same_named_files_in_two_checkouts_never_share_local_changes() {
    let a = Checkout::new();
    let b = Checkout::new();
    a.write("code.py", "def private_a(): pass\n");
    b.write("code.py", "def private_b(): pass\n");
    let other = Graph::open(&b.root, &a.temp.path().join("state")).unwrap();
    assert_eq!(a.find("private_a").roots.len(), 1);
    assert!(
        other
            .explore(&View::Working, "private_a", Limits::default())
            .unwrap()
            .result
            .roots
            .is_empty()
    );
    assert_eq!(a.graph.index(&View::Working, false).unwrap().parsed, 0);
    assert!(a.find("private_b").roots.is_empty());
}

#[test]
fn concurrent_refreshes_publish_one_complete_manifest() {
    let c = Checkout::new();
    c.write("lib.ts", "export function load() {}");
    c.graph.index(&View::Working, false).unwrap();
    c.write("user.ts", "function start() { load(); }");
    let graph = c.graph.clone();
    let other = std::thread::spawn(move || {
        graph
            .explore(&View::Working, "load", Limits::default())
            .unwrap()
    });
    let first = c
        .graph
        .explore(&View::Working, "load", Limits::default())
        .unwrap();
    let second = other.join().unwrap();
    assert_eq!(first.index.snapshot, second.index.snapshot);
    assert_eq!(first.index.parsed + second.index.parsed, 1);
    assert_eq!(first.result.edges.len(), 1);
    assert_eq!(second.result.edges.len(), 1);
}

#[test]
fn import_aliases_keep_the_location_of_the_call() {
    let c = Checkout::new();
    c.write("lib.ts", "export function dispatch(){}");
    let src = "import {dispatch as submit} from './lib'; function work(){submit();}";
    c.write("client.ts", src);
    let result = c.find("dispatch");
    assert!(
        result
            .edges
            .iter()
            .any(|e| e.kind == "may_call" && &src[e.start..e.end] == "submit"),
        "{result:?}"
    );
}

#[test]
fn declared_interfaces_connect_to_matching_members_in_their_language() {
    let c = Checkout::new();
    c.write("a.php","<?php interface Port {function send();} class Letter implements Port {function send(){} function close(){}}");
    c.write(
        "b.ts",
        "interface Port {send(): void;} class Note implements Port {send(){} close(){}}",
    );
    let graph = c.find("Port::send");
    assert_eq!(graph.roots.len(), 2);
    for root in graph.roots {
        let links = graph
            .edges
            .iter()
            .filter(|e| e.to == root && e.kind == "implements")
            .collect::<Vec<_>>();
        assert_eq!(links.len(), 1, "{links:?}");
        assert_eq!(
            graph.nodes[&links[0].from].language,
            graph.nodes[&root].language
        );
    }
}

#[test]
fn long_builder_chains_keep_their_final_call() {
    let c = Checkout::new();
    let chain = ".with_item()".repeat(420);
    c.write(
        "src/lib.rs",
        &format!("struct Bag; impl Bag {{ fn finish(self){{}} }} fn run(){{Bag{chain}.finish();}}"),
    );
    let answer = c
        .graph
        .explore(&View::Working, "Bag::finish", Limits::default())
        .unwrap();
    assert_eq!(answer.index.languages["rust"].incomplete, 0);
    assert!(
        answer
            .result
            .edges
            .iter()
            .any(|e| e.kind == "may_call" && answer.result.nodes[&e.from].name == "run")
    );
}

fn digest(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

// Encode the wire fields independently of the importer, including a legacy packed range.
#[derive(Message)]
struct WireIndex {
    #[prost(bytes = "vec", tag = "1")]
    metadata: Vec<u8>,
    #[prost(message, repeated, tag = "2")]
    documents: Vec<WireDocument>,
}
#[derive(Message)]
struct WireDocument {
    #[prost(string, tag = "1")]
    path: String,
    #[prost(message, repeated, tag = "2")]
    uses: Vec<WireUse>,
    #[prost(int32, tag = "6")]
    encoding: i32,
}
#[derive(Message)]
struct WireUse {
    #[prost(int32, repeated, tag = "1")]
    range: Vec<i32>,
    #[prost(string, tag = "2")]
    symbol: String,
    #[prost(int32, tag = "3")]
    roles: i32,
}

#[test]
fn a_verified_binding_across_languages_is_visible_from_both_ends() {
    let c = Checkout::new();
    let source = "export function deliver() {}";
    let user = "function run() { deliver(); }";
    c.write("service.ts", source);
    c.write("consumer.js", user);
    c.write("other.js", "function unrelated() { deliver(); }");
    let revision = c.commit();
    let view = View::Revision(revision.clone());
    let site = |path: &str, text: &str, roles| {
        let start = text.find("deliver").unwrap() as i32;
        WireDocument {
            path: path.into(),
            encoding: 1,
            uses: vec![WireUse {
                range: vec![0, start, start + 7],
                symbol: "service/deliver".into(),
                roles,
            }],
        }
    };
    let data = WireIndex {
        metadata: b"\x12\x06\x0a\x01x\x12\x011\x1a\x09file:///p".to_vec(),
        documents: vec![site("service.ts", source, 1), site("consumer.js", user, 0)],
    }
    .encode_to_vec();
    let m = serde_json::json!({"revision":revision,"project_root":"file:///p","build":"js",
        "indexer":"x","version":"1","sha256":digest(&data),
        "files":{"service.ts":digest(source.as_bytes()),"consumer.js":digest(user.as_bytes())}});
    let file = c.temp.path().join("index.scip");
    let manifest = c.temp.path().join("manifest.json");
    fs::write(&file, &data).unwrap();
    fs::write(&manifest, m.to_string()).unwrap();
    assert_eq!(c.graph.import_scip(&file, &manifest).unwrap().bindings, 1);
    for query in ["run", "deliver"] {
        let g = c
            .graph
            .explore(&view, query, Limits::default())
            .unwrap()
            .result;
        assert_eq!(g.edges.len(), 1, "{query}");
        let edge = &g.edges[0];
        assert_eq!(g.nodes[&edge.from].name, "run");
        assert_eq!(g.nodes[&edge.to].name, "deliver");
        assert_eq!(edge.evidence, "scip");
        assert_eq!(edge.kind, "calls");
    }
}

#[test]
fn verified_scip_resolves_an_alias_at_utf16_offsets_and_invalid_replacements_roll_back() {
    let c = Checkout::new();
    let source = "def send(): pass\n";
    let user = "def run(): print('🌍'); deliver()\n";
    c.write("api.py", source);
    c.write("client.py", user);
    let revision = c.commit();
    let view = View::Revision(revision.clone());
    let column = user.split_once("deliver").unwrap().0.encode_utf16().count() as i32;
    let occurrence = |path: &str, start: i32, len: i32, roles: i32| WireDocument {
        path: path.into(),
        encoding: 2,
        uses: vec![WireUse {
            range: vec![0, start, start + len],
            symbol: "api/send".into(),
            roles,
        }],
    };
    let data = WireIndex {
        metadata: b"\x12\x06\x0a\x01x\x12\x011\x1a\x09file:///p".to_vec(),
        documents: vec![
            occurrence("api.py", 4, 4, 1),
            occurrence("client.py", column, 7, 0),
        ],
    }
    .encode_to_vec();
    let mut m = serde_json::json!({"revision":revision,"project_root":"file:///p","build":"debug",
        "indexer":"x","version":"1","sha256":digest(&data),
        "files":{"api.py":digest(source.as_bytes()),"client.py":digest(user.as_bytes())}});
    let file = c.temp.path().join("index.scip");
    let manifest = c.temp.path().join("manifest.json");
    fs::write(&file, &data).unwrap();
    fs::write(&manifest, m.to_string()).unwrap();
    let imported = c.graph.import_scip(&file, &manifest).unwrap();
    assert_eq!(imported.bindings, 1);
    m["files"]["api.py"] = "wrong".into();
    fs::write(&manifest, m.to_string()).unwrap();
    assert!(c.graph.import_scip(&file, &manifest).is_err());
    let report = c.graph.explore(&view, "send", Limits::default()).unwrap();
    assert_eq!(report.index.semantic[0].bindings, 1);
    let edge = &report.result.edges[0];
    assert_eq!(edge.kind, "calls");
    assert_eq!(edge.evidence, "scip");
    assert_eq!(&user[edge.start..edge.end], "deliver");
    assert!(c.find("send").edges.is_empty());
    c.write("api.py", "def send(): return 1\n");
    let next = View::Revision(c.commit());
    let impact = c.graph.impact(&revision, &next, Limits::default()).unwrap();
    assert!(impact.before.edges.iter().any(|e| e.evidence == "scip"));
    assert!(impact.after.edges.is_empty());
    let fresh = c.graph.explore(&next, "send", Limits::default()).unwrap();
    assert!(fresh.index.semantic.is_empty());
    assert!(fresh.result.edges.is_empty());
}

fn reference(path: &str, symbol: &str, part: Part) -> Anchor {
    Anchor {
        id: "Delivery.md#^entry".into(),
        path: path.into(),
        symbol: symbol.into(),
        part,
    }
}

#[test]
fn anchors_distinguish_signatures_implementations_and_formatting() {
    for (path, source) in [
        (
            "client.rs",
            r#"struct Mail; impl Mail { fn send(n: i32) { if n > 1 { log("a b"); } } fn other(){log("x");} }"#,
        ),
        (
            "client.php",
            r#"<?php class Mail { function send(int $n) { if ($n > 1) { log("a b"); } } function other(){log("x");} }"#,
        ),
    ] {
        let c = Checkout::new();
        c.write(path, source);
        let base = c.commit();
        let citations = [
            reference(path, "Mail::send", Part::Definition),
            reference(path, "Mail::send", Part::Signature),
        ];
        let compare = |text: &str, expected: [Verdict; 2]| {
            c.write(path, text);
            let report = c
                .graph
                .check_anchors(&base, &View::Working, &citations)
                .unwrap();
            assert_eq!(
                report.checks.iter().map(|r| r.verdict).collect::<Vec<_>>(),
                expected,
                "{path} {text}"
            );
            assert_eq!(report.all_unchanged, expected == [Verdict::Unchanged; 2]);
        };
        compare(
            &source
                .replace("send(", "\n    send ( ")
                .replace(" > 1", "  >  1")
                .replace("log(\"x\")", "other()"),
            [Verdict::Unchanged; 2],
        );
        compare(
            &source.replace("a b", "a  b"),
            [Verdict::Changed, Verdict::Unchanged],
        );
        compare(
            &source.replace("> 1", "> 2"),
            [Verdict::Changed, Verdict::Unchanged],
        );
        compare(
            &source.replace("log(", "audit("),
            [Verdict::Changed, Verdict::Unchanged],
        );
        compare(
            &source.replace("i32", "i64").replace("int ", "float "),
            [Verdict::Changed; 2],
        );
        compare(&source.replace("send(", "deliver("), [Verdict::Missing; 2]);
        compare(&source.replace("send(", "send(("), [Verdict::Uncertain; 2]);
        fs::remove_file(c.root.join(path)).unwrap();
        let absent = c
            .graph
            .check_anchors(&base, &View::Working, &citations)
            .unwrap();
        assert_eq!(absent.checks[0].verdict, Verdict::Missing);
        let staged = c
            .graph
            .check_anchors(&base, &View::Staged, &citations)
            .unwrap();
        assert!(staged.all_unchanged);
        assert!(!c.temp.path().join("state").exists());
    }
}

#[test]
fn an_uncertain_anchor_never_clears_a_review() {
    let c = Checkout::new();
    c.write("lib.rs", "trait Port {fn call(&self);} fn run() {}");
    c.write("main.py", "def route(): pass\n");
    c.write("main.ts", "export const save = (n: number) => n + 1;");
    c.write("config.ini", "mode=1");
    let base = c.commit();
    c.write(
        "lib.rs",
        "trait Port {fn call(&self);} fn run() {} mod child{ fn run() {} }",
    );
    c.write("main.ts", "export const save = (n: number) => n + 2;");
    let refs = [
        reference("lib.rs", "Port::call", Part::Definition),
        reference("lib.rs", "run", Part::Signature),
        reference("config.ini", "mode", Part::Definition),
        reference("main.py", "route", Part::Definition),
        reference("main.ts", "save", Part::Signature),
        reference("main.ts", "save", Part::Definition),
        reference("main.ts", "absent", Part::Definition),
    ];
    let report = c.graph.check_anchors(&base, &View::Working, &refs).unwrap();
    assert!(!report.all_unchanged);
    assert_eq!(
        report.checks.iter().map(|r| r.verdict).collect::<Vec<_>>(),
        [
            Verdict::Uncertain,
            Verdict::Uncertain,
            Verdict::Uncertain,
            Verdict::Unchanged,
            Verdict::Unchanged,
            Verdict::Changed,
            Verdict::Uncertain
        ]
    );
    assert!(matches!(
        report.checks[1].after,
        Evidence::Uncertain {
            reason: "ambiguous_declaration"
        }
    ));
    c.write("main.py", &" ".repeat(2 * 1024 * 1024 + 1));
    let unavailable = c
        .graph
        .check_anchors(&base, &View::Working, &refs[3..4])
        .unwrap();
    assert_eq!(unavailable.checks[0].verdict, Verdict::Uncertain);
    assert!(c.graph.check_anchors(&base, &View::Working, &[]).is_err());
    assert!(
        c.graph
            .check_anchors(
                &base,
                &View::Working,
                &[reference("../other.py", "run", Part::Definition)]
            )
            .is_err()
    );
}
