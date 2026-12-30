//! The questions to the code of a checkout, as the binary answers them to a person and to a program.

mod adapters;
mod agents;
mod evidence;
#[cfg(unix)]
mod kept_code;
mod measure;

use std::path::PathBuf;
use std::process::{Command, Output};

use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tempfile::TempDir;
use yw_code_model::answer::{
    Answer, Exploration, Found, Impact, Implementation, NodeKey, TypeAnswer,
};
use yw_code_model::evidence::{Confidence, Relation};
use yw_code_model::gaps::StopReason;

use crate::support::{git, status, text, write};

/// A trait whose program is chosen while the work runs, two that are shipped and one for tests.
const AGENTS: &str = "pub trait Program {
    fn invocation(&self, order: u8) -> String;
}
pub struct Swift;
impl Program for Swift {
    fn invocation(&self, _order: u8) -> String { String::new() }
}
pub struct Steady;
impl Program for Steady {
    fn invocation(&self, _order: u8) -> String { String::new() }
}
pub fn carry_out(program: &dyn Program) -> String {
    program.invocation(1)
}
pub fn guess(any: impl Fn() -> u8) { any().invocation(2); }
pub struct Profile { main: Box<dyn Program> }
pub const SPARE: &dyn Program = &Steady;
#[cfg(test)]
mod tests {
    use super::*;
    struct Kept { program: Box<dyn Program> }
    struct Scripted;
    impl Program for Scripted {
        fn invocation(&self, _order: u8) -> String { String::new() }
    }
    #[test]
    fn it_is_carried_out() { carry_out(&Scripted); }
}
";

const MANIFEST: &str = "[package]\nname = \"post\"\nversion = \"0.1.0\"\n";

/// A checkout nobody is signed in to, with a state directory beside it that does not exist yet.
struct Checkout {
    root: TempDir,
    repo: PathBuf,
}

impl Checkout {
    fn of(files: &[(&str, &str)]) -> Self {
        let root = tempfile::tempdir().unwrap();
        let repo = root.path().join("repo");
        let checkout = Self { root, repo };
        std::fs::create_dir(checkout.repo()).unwrap();
        git(&checkout.repo(), &["init", "-q"]);
        for (path, content) in files {
            write(&checkout.repo(), path, content);
        }
        checkout
    }

    fn repo(&self) -> PathBuf {
        self.repo.clone()
    }

    fn state(&self) -> PathBuf {
        self.root.path().join("state")
    }

    fn commit(&self) {
        git(&self.repo(), &["add", "."]);
        let who = [
            "-c",
            "user.name=Tester",
            "-c",
            "user.email=test@example.com",
            "-c",
            "commit.gpgsign=false",
        ];
        git(
            &self.repo(),
            &[&who[..], &["commit", "-qm", "example"]].concat(),
        );
    }

    fn yw(&self, args: &[&str]) -> Output {
        yw(&self.repo(), &self.state(), args)
    }

    /// What a person reads.
    fn told(&self, args: &[&str]) -> String {
        let out = self.yw(args);
        assert_eq!(status(&out), 0, "{args:?}: {}", text(&out.stderr));
        text(&out.stdout)
    }

    /// What a program reads.
    fn json<T: DeserializeOwned>(&self, args: &[&str]) -> T {
        serde_json::from_str(&self.told(&[&["--json"], args].concat())).unwrap()
    }
}

fn yw(repo: &std::path::Path, state: &std::path::Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_yw"))
        .current_dir(repo)
        .env("YW_STATE_DIR", state)
        .args(args)
        .output()
        .unwrap()
}

/// The part of an answer below a heading, up to the next blank line.
fn section<'a>(told: &'a str, heading: &str) -> &'a str {
    let below = told.split_once(&format!("{heading}\n"));
    let (_, below) = below.unwrap_or_else(|| panic!("{heading} is not in:\n{told}"));
    below.split("\n\n").next().unwrap()
}

#[test]
fn a_census_before_any_index_tells_what_to_expect_and_writes_nothing() {
    let checkout = Checkout::of(&[
        ("Cargo.toml", MANIFEST),
        ("src/lib.rs", AGENTS),
        ("web/app.ts", "export function start() {}\n"),
        ("notes.zig", "pub fn start() void {}\n"),
        ("deploy/server.pem", "made-up\n"),
    ]);
    let census: Value = checkout.json(&["code", "census"]);
    assert_eq!(census["languages"], json!({"rust": 1, "typescript": 1}));
    assert_eq!(census["packages"][0]["manifest"], "Cargo.toml");
    assert_eq!(census["excluded"], json!({"secret": 1}));
    assert_eq!(census["unread"], json!({"zig": 1}));
    assert_eq!(
        census["expected"],
        json!({"rust": "declared", "typescript": "declared"})
    );
    let adapters = census["adapters"].as_array().unwrap();
    let rust = adapters.iter().find(|one| one["language"] == "rust");
    let rust = rust.unwrap();
    assert!(!rust["grammar"].as_str().unwrap().is_empty());
    assert_eq!(rust["calls"], true);

    let told = checkout.told(&["code", "census"]);
    for part in [
        rust["grammar"].as_str().unwrap(),
        "calls, types, conditions of compilation",
        "cargo post  Cargo.toml",
        "1 file may hold a secret",
        "zig  1 file",
    ] {
        assert!(told.contains(part), "{part}:\n{told}");
    }
    assert!(!checkout.state().exists());
}

#[test]
fn a_question_is_answered_with_uses_what_chooses_tests_and_the_code() {
    let checkout = Checkout::of(&[("Cargo.toml", MANIFEST), ("src/lib.rs", AGENTS)]);
    let question = "Who uses Program::invocation, and what is to be checked?";
    let answer: Answer<Exploration> = checkout.json(&["explore", question]);
    assert_eq!(answer.found(), Found::Yes);
    assert_eq!(
        answer.result.roots[0].address.qualified,
        "Program::invocation"
    );
    let is_for_tests = |one: &&Implementation| {
        let mut nodes = answer.result.nodes.iter();
        let node = nodes.find(|node| node.key == one.implementation).unwrap();
        node.test
    };
    let all = answer.result.implementations.iter();
    let (tests, shipped): (Vec<_>, Vec<_>) = all.partition(is_for_tests);
    assert_eq!((shipped.len(), tests.len()), (2, 1));
    for one in shipped {
        let chosen = one.chosen_by.as_ref().unwrap();
        assert!(chosen.contains("`program` (src/lib.rs:12:18)"), "{chosen}");
        let kept = "`Profile::main` (src/lib.rs:16:22), `SPARE` (src/lib.rs:17:11), `tests::Kept::program`";
        assert!(chosen.contains(kept), "{chosen}");
    }

    let told = checkout.told(&["explore", question]);
    let part = |heading: &str| section(&told, heading);
    assert!(
        part("Proven uses").contains("carry_out  calls  Program::invocation  src/lib.rs:13:13")
    );
    assert!(!part("Proven uses").contains("guess"), "{told}");
    let shipped = part("What may run in its place");
    assert!(shipped.contains("<Swift as Program>::invocation"), "{told}");
    assert!(
        shipped.contains("carry_out takes it from `program`"),
        "{told}"
    );
    assert!(!shipped.contains("Scripted"), "{told}");
    assert!(part("What may run in its place, for tests only").contains("Scripted"));
    assert!(part("Code").contains("fn invocation(&self, order: u8) -> String;"));
    assert!(
        !checkout
            .told(&["explore", question, "--no-text"])
            .contains("\nCode\n")
    );
}

/// The question that this repository has of itself. Its answer is known for one commit, which a clone
/// without history does not hold.
#[test]
fn the_choice_of_a_program_is_told_for_a_commit_of_this_repository() {
    const COMMIT: &str = "5499c6d5";
    let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let commit = format!("{COMMIT}^{{commit}}");
    let held = Command::new("git")
        .current_dir(&repo)
        .args(["cat-file", "-e", &commit])
        .output()
        .unwrap();
    if !held.status.success() {
        eprintln!("left out: this clone does not hold the commit {COMMIT}");
        return;
    }
    let state = tempfile::tempdir().unwrap();
    let question = "Хто використовує AgentProgram::invocation і що доведеться перевірити?";
    let args = [
        "--json", "explore", "--rev", COMMIT, "--time", "600", question,
    ];
    let out = yw(&repo, state.path(), &args);
    assert_eq!(status(&out), 0, "{}", text(&out.stderr));
    let answer: Answer<Exploration> = serde_json::from_slice(&out.stdout).unwrap();
    let result = &answer.result;
    let node = |key: &NodeKey| result.nodes.iter().find(|node| node.key == *key).unwrap();
    let name = |key: &NodeKey| node(key).address.qualified.as_str();

    let [root] = result.roots.as_slice() else {
        panic!("{:?}", result.roots);
    };
    assert_eq!(root.address.qualified, "AgentProgram::invocation");
    let call = result
        .links
        .iter()
        .find(|link| *link.to() == root.address.key() && name(link.from()) == "Agents::carry_out");
    let call = call.unwrap();
    assert_eq!(
        (call.relation(), call.confidence()),
        (Relation::Calls, Confidence::Proven)
    );

    let all = result.implementations.iter();
    let (tests, shipped): (Vec<_>, Vec<_>) = all.partition(|one| node(&one.implementation).test);
    assert_eq!((shipped.len(), tests.len()), (2, 6));
    for one in shipped {
        let path = &node(&one.implementation).address.path;
        assert!(path.as_str().starts_with("crates/host-"), "{path}");
        let chosen = one.chosen_by.as_ref().unwrap();
        let source =
            "Agents::carry_out takes it from `program` (crates/run-local/src/launch.rs:249:9)";
        assert!(chosen.contains(source), "{chosen}");
        for kept in [
            "`Programs::implementer` (crates/run-local/src/programs.rs:14:9)",
            "`Programs::reviewer` (crates/run-local/src/programs.rs:16:9)",
        ] {
            assert!(chosen.contains(kept), "{kept}: {chosen}");
        }
    }
}

#[test]
fn a_use_that_is_only_possible_is_told_apart_with_its_reason() {
    let source = "pub trait Port { fn carry(&self); }
pub struct Desk { port: Box<dyn Port> }
impl Desk { pub fn send(&self) { self.port.carry(); } }
";
    let checkout = Checkout::of(&[("lib.rs", source)]);
    let told = checkout.told(&["explore", "Port::carry"]);
    let possible = section(&told, "Possible uses");
    assert!(
        possible.contains("Desk::send  may call  Port::carry  lib.rs:3:44"),
        "{told}"
    );
    assert!(possible.contains("assumed at lib.rs:2:"), "{told}");
    assert!(!told.contains("Proven uses"), "{told}");
}

#[test]
fn an_empty_answer_says_whether_everything_was_seen_and_is_no_failure() {
    let checkout = Checkout::of(&[
        ("a.php", "<?php\nclass Post { function send() {} }\n"),
        ("b.php", "<?php\nclass Mail { function send() {} }\n"),
    ]);
    let nothing = checkout.told(&["explore", "absent()"]);
    assert!(
        nothing.contains("There is no such definition."),
        "{nothing}"
    );
    let several = checkout.told(&["explore", "send()"]);
    assert!(several.contains("Several definitions fit."), "{several}");
    assert!(several.contains("yw explore a.php:2:23"), "{several}");

    write(&checkout.repo(), "c.php", "<?php\nfunction broken( {\n");
    let unsure = checkout.told(&["explore", "absent()"]);
    assert!(unsure.contains("not everything is known"), "{unsure}");
    assert!(
        section(&unsure, "Not known").contains("c.php:2"),
        "{unsure}"
    );
}

#[test]
fn an_answer_that_was_cut_goes_on_where_it_ended() {
    let callers: String = (0..6)
        .map(|number| format!("function use{number}() {{ send(); }}\n"))
        .collect();
    let checkout = Checkout::of(&[("a.php", &format!("<?php\nfunction send() {{}}\n{callers}"))]);
    let ask = ["explore", "send()", "--limit", "3"];
    let mut parts = 1;
    let mut answer: Answer<Exploration> = checkout.json(&ask);
    let first = checkout.told(&ask);
    let mut seen: Vec<String> = Vec::new();
    loop {
        let links = answer.result.links.iter();
        seen.extend(links.map(|link| link.from().to_string()));
        let Some(more) = answer.more.clone() else {
            break;
        };
        if parts == 1 {
            assert_eq!(answer.stopped(), Some(StopReason::Nodes));
            assert!(first.contains(&format!("--continue {more}")), "{first}");
            let other = checkout.yw(&["explore", "use1()", "--continue", more.as_str()]);
            assert_ne!(status(&other), 0);
            assert!(text(&other.stderr).contains("another question"));
        }
        parts += 1;
        assert!(parts <= 10);
        answer = checkout.json(&[&ask[..], &["--continue", more.as_str()]].concat());
    }
    let told = seen.len();
    seen.sort();
    seen.dedup();
    assert_eq!((told, seen.len()), (6, 6));
}

#[test]
fn the_code_of_a_commit_is_shown_with_what_the_working_tree_has_instead() {
    let checkout = Checkout::of(&[
        ("a.php", "<?php\nfunction send() { return 1; }\n"),
        ("b.php", "<?php\nfunction pack() {}\n"),
    ]);
    checkout.commit();
    write(
        &checkout.repo(),
        "a.php",
        "<?php\n\nfunction send() { return 2; }\n",
    );
    std::fs::remove_file(checkout.repo().join("b.php")).unwrap();
    let ask = ["explore", "send()", "pack()", "--rev", "HEAD"];
    let told = checkout.told(&ask);
    let code = section(&told, "Code");
    let (before, after) = code
        .split_once("the working tree has another text, a.php:3:10")
        .unwrap();
    assert!(
        before.contains("return 1;") && after.contains("return 2;"),
        "{told}"
    );
    assert!(
        code.contains("the working tree does not have this file"),
        "{told}"
    );
}

#[test]
fn several_names_in_one_question_are_joined_by_the_way_between_them() {
    let source =
        "<?php\nfunction send() {}\nfunction pack() { send(); }\nfunction run() { pack(); }\n";
    let checkout = Checkout::of(&[("a.php", source)]);
    let answer: Answer<Exploration> = checkout.json(&["explore", "run()", "send()"]);
    assert_eq!(answer.result.roots.len(), 2);
    let told = checkout.told(&["explore", "run()", "send()"]);
    let ways = section(&told, "Ways between them");
    assert!(ways.contains("run → pack → send"), "{told}");
}

#[test]
fn a_change_is_told_with_who_depends_on_it() {
    let checkout = Checkout::of(&[
        ("a.php", "<?php\nfunction send() {}\nfunction gone() {}\n"),
        ("b.php", "<?php\nfunction run() { send(); gone(); }\n"),
    ]);
    checkout.commit();
    write(
        &checkout.repo(),
        "a.php",
        "<?php\nfunction send(int $to) {}\n",
    );
    let impact: Answer<Impact> = checkout.json(&["impact"]);
    assert_eq!(impact.result.changes.len(), 2);
    let told = checkout.told(&["impact"]);
    let changed = section(&told, "Changed");
    assert!(
        changed.contains("signature changed  send  a.php:2:10"),
        "{told}"
    );
    assert!(changed.contains("removed  gone  a.php:3:10"), "{told}");
    let broken = section(&told, "Uses that lead nowhere now");
    assert!(broken.contains("run  calls  gone  b.php:2:26"), "{told}");
    let others = section(&told, "Who depends on it");
    assert!(others.contains("run  calls  send  b.php:2:18"), "{told}");
}

#[test]
fn a_place_is_told_with_its_type_and_what_says_so() {
    let source = "<?php\nclass Letter {}\nfunction pack(): ?Letter { return null; }\nfunction run() { $one = pack(); return $one; }\n";
    let checkout = Checkout::of(&[("a.php", source)]);
    let answer: Answer<TypeAnswer> = checkout.json(&["code", "type", "a.php:4:40"]);
    let names: Vec<_> = answer.result.variants.iter().map(|one| &one.name).collect();
    assert_eq!(names, ["Letter", "null"]);
    let told = checkout.told(&["code", "type", "a.php:4:40"]);
    assert!(told.contains("Letter  a.php:2:7  [proven]"), "{told}");
    assert!(told.contains("a.php:4:25  returned by a call"), "{told}");

    let refused = checkout.yw(&["code", "type", "a.php:4"]);
    assert_eq!(status(&refused), 2);
    let missing = checkout.yw(&["code", "type", "a.php:9:1"]);
    assert!(text(&missing.stderr).contains("no line 9"));
}

#[test]
fn a_status_says_what_is_kept_and_what_to_do() {
    let checkout = Checkout::of(&[("a.php", "<?php\nfunction send() {}\n")]);
    let status = |args: &[&str]| checkout.told(&[&["code", "status"], args].concat());
    assert!(status(&[]).contains("yw code sync"));
    checkout.told(&["code", "sync"]);
    let current = status(&[]);
    assert!(current.contains("the files changed: 1 file"), "{current}");
    assert!(!current.contains("yw code sync"), "{current}");
    write(&checkout.repo(), "a.php", "<?php\nfunction broken( {\n");
    checkout.told(&["code", "sync"]);
    let unknown = status(&[]);
    let unknown = section(&unknown, "Not known in a file by itself");
    assert!(unknown.contains("1 place"), "{unknown}");
    checkout.commit();
    let head = git(&checkout.repo(), &["rev-parse", "HEAD"]);
    let stale = status(&[]);
    assert!(stale.contains(head.trim()), "{stale}");
    assert!(stale.contains("yw code sync"), "{stale}");
}

#[test]
fn nothing_that_a_repository_holds_steers_the_terminal() {
    let hostile = "a\u{1b}[2J\u{202e}b";
    let manifest = json!({"name": hostile, "version": "1.0.0"}).to_string();
    let source = format!(
        "export class Post {{ '{hostile}'() {{ /* {hostile} */ }} }}\nexport function send() {{ return '{hostile}\u{9b}'; }}\n"
    );
    let checkout = Checkout::of(&[("package.json", &manifest), ("a.ts", &source)]);
    let is_steering = |letter: char| letter.is_control() && letter != '\n' || letter == '\u{202e}';
    for args in [
        &["code", "census"][..],
        &["explore", "Post"],
        &["explore", "a.ts:1:22"],
        &["explore", "send()"],
        &["--json", "code", "census"],
        &["--json", "explore", "send()"],
    ] {
        let told = checkout.told(args);
        assert!(!told.contains(is_steering), "{args:?}: {told:?}");
    }
    let refused = checkout.yw(&["code", "type", "\u{202e}.ts:9:1"]);
    assert_eq!(status(&refused), 2);
    assert!(!text(&refused.stderr).contains(is_steering));
    let code = checkout.told(&["explore", "send()"]);
    assert!(code.contains("⟨U+202E⟩"), "{code}");
    let answer: Answer<Exploration> = checkout.json(&["explore", "send()"]);
    let fragment = answer.result.fragments[0].text.as_ref().unwrap();
    assert!(fragment.contains(hostile));
}
