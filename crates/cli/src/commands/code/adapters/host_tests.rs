use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use nix::sys::signal::kill;
use nix::unistd::Pid;
use tempfile::TempDir;
use yw_code_graph::ports::{About, AdapterFault, AdapterHost, AskedAt, FaultKind, RunningAdapter};
use yw_code_model::adapter::{
    AskedPlace, FileAsked, Located, Operation, StatedLocation, StatedPlace,
};
use yw_code_model::digest::Digest;
use yw_code_model::names::{Language, RelativePath};
use yw_code_model::place::{Encoding, Place, Span};
use yw_code_model::snapshot::{Layer, Revision};

use super::super::plays::{API, API_PATH, CLIENT, interpreter, script};
use super::super::settings::parse;
use super::ProcessHost;

/// A checkout, and beside it the programs of a test.
struct World {
    temp: TempDir,
}

impl World {
    fn new() -> Self {
        let world = Self {
            temp: tempfile::tempdir().unwrap(),
        };
        fs::create_dir(world.root()).unwrap();
        fs::write(world.root().join("client.php"), CLIENT).unwrap();
        fs::write(world.root().join(API_PATH), API).unwrap();
        world
    }

    fn root(&self) -> PathBuf {
        self.temp.path().canonicalize().unwrap().join("repo")
    }

    /// Starts the program that plays something, by an entry with these lines beside it.
    fn start(&self, plays: &str, lines: &str) -> Result<Box<dyn RunningAdapter>, AdapterFault> {
        let (program, digest) = script(self.temp.path(), plays);
        self.start_as(&program, digest, lines)
    }

    fn start_as(
        &self,
        program: &Path,
        digest: Digest,
        lines: &str,
    ) -> Result<Box<dyn RunningAdapter>, AdapterFault> {
        let version = if lines.contains("version") {
            ""
        } else {
            "version = \"1.2\""
        };
        let operations = if lines.contains("operations") {
            ""
        } else {
            "operations = [\"facts\", \"definition\", \"overview\"]"
        };
        let text = format!(
            "[[adapter]]\nid = \"reader\"\nprogram = {program:?}\nsha256 = \"{digest}\"\n\
             languages = [\"php\"]\nenvironment = [\"LISTED\"]\n{version}\n{operations}\n{lines}\n"
        );
        let own = |name: &str| std::env::var(name).unwrap();
        let env = HashMap::from([
            ("PATH".to_owned(), own("PATH")),
            ("HOME".to_owned(), own("HOME")),
            ("LISTED".to_owned(), "1".to_owned()),
            ("A_SECRET".to_owned(), "1".to_owned()),
        ]);
        let host = ProcessHost::new(parse(&text).unwrap(), env, Arc::default());
        let [program] = host.programs() else {
            panic!("one program")
        };
        let revision = Revision::parse(&"a".repeat(40)).unwrap();
        let about = About {
            root: &self.root(),
            revision: &revision,
            layer: Layer::Working,
        };
        host.start(program, &about)
    }
}

/// The call in `client.php`.
fn ask(adapter: &mut dyn RunningAdapter, operation: Operation) -> Result<Located, AdapterFault> {
    let place = AskedPlace {
        path: RelativePath::parse("client.php").unwrap(),
        digest: Digest::of(CLIENT.as_bytes()),
        span: Span { start: 38, end: 42 },
        place: Place {
            line: 2,
            column: 33,
        },
        qualified: None,
    };
    adapter.locate(
        operation,
        AskedAt {
            place: &place,
            language: &Language::parse("php").unwrap(),
            text: CLIENT,
        },
    )
}

fn refusal(started: Result<Box<dyn RunningAdapter>, AdapterFault>) -> AdapterFault {
    match started {
        Ok(_) => panic!("it was started"),
        Err(fault) => fault,
    }
}

/// Waits until a process is gone.
fn is_gone(id: i32) -> bool {
    let began = Instant::now();
    while began.elapsed() < Duration::from_secs(10) {
        if kill(Pid::from_raw(id), None).is_err() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}

#[test]
fn a_program_is_asked_by_the_contract_and_sees_only_the_variables_that_its_entry_lists() {
    let world = World::new();
    let mut adapter = world.start("a-reader", "").unwrap();
    let file = FileAsked {
        path: RelativePath::parse("client.php").unwrap(),
        digest: Digest::of(CLIENT.as_bytes()),
    };
    let fetched = adapter.facts(&file).unwrap();
    assert_eq!(
        (fetched.path.as_str(), fetched.digest),
        ("client.php", file.digest)
    );
    assert_eq!(fetched.error.as_deref(), Some("nothing is read here"));

    let located = ask(adapter.as_mut(), Operation::Definition).unwrap();
    let span = Span { start: 15, end: 19 };
    assert_eq!(
        located.locations,
        [StatedLocation {
            path: API_PATH.to_owned(),
            digest: Some(Digest::of(API.as_bytes())),
            at: StatedPlace::Bytes { span },
        }]
    );

    let names = adapter.overview("which variables").unwrap();
    let names: Vec<&str> = names.split(' ').collect();
    for listed in ["PATH", "HOME", "LISTED"] {
        assert!(names.contains(&listed), "{listed}: {names:?}");
    }
    // One that yw knows of, and one that this very process was started with.
    assert!(std::env::var_os("CARGO_MANIFEST_DIR").is_some());
    for other in ["A_SECRET", "CARGO_MANIFEST_DIR"] {
        assert!(!names.contains(&other), "{other}");
    }
}

#[test]
fn a_program_that_cannot_be_talked_to_says_why() {
    for (plays, lines, kind, told) in [
        ("of-another-contract", "", FaultKind::Failed, "version 2"),
        ("silent", "start_ms = 300", FaultKind::Silent, "300 ms"),
        (
            "at-work-for-ever",
            "start_ms = 1500",
            FaultKind::Silent,
            "after 1500 ms: start_ms in its entry gives it longer",
        ),
        ("floods", "", FaultKind::Failed, "longer than"),
        ("breaks", "", FaultKind::Failed, "no index"),
        (
            "for-another-commit",
            "",
            FaultKind::Failed,
            "another version",
        ),
        ("a-reader", "version = \"1.1\"", FaultKind::Failed, "1.2"),
        (
            "a-reader",
            "operations = [\"consumers\"]",
            FaultKind::Failed,
            "consumers",
        ),
    ] {
        let fault = refusal(World::new().start(plays, lines));
        assert_eq!(fault.kind, kind, "{plays}: {fault}");
        assert!(fault.ends, "{plays}");
        assert!(fault.in_full().contains(told), "{plays}: {fault}");
        // What a program writes itself may quote a file, and what is told of the fault is published.
        let wrote = fault.said.as_deref().unwrap_or_default();
        let is_its_own = plays == "breaks";
        assert_eq!(wrote.contains(told), is_its_own, "{plays}: {fault:?}");
        assert_eq!(
            fault.detail.contains(told),
            !is_its_own,
            "{plays}: {fault:?}"
        );
    }
}

/// The numbers of the program and of what it started.
fn ids_of(world: &World) -> [i32; 2] {
    let ids = fs::read_to_string(world.root().join("ids")).unwrap();
    let (child, program) = ids.split_once(' ').unwrap();
    [child, program].map(|id| id.parse().unwrap())
}

#[test]
fn a_program_that_goes_wrong_over_a_question_holds_it_to_its_limit_and_nothing_of_it_stays() {
    for (plays, kind) in [
        ("hangs", FaultKind::Silent),
        ("talks", FaultKind::Silent),
        ("floods-later", FaultKind::Failed),
        // Its output is held open by what it started, so that its end cannot be heard.
        ("dies", FaultKind::Silent),
    ] {
        let world = World::new();
        let mut adapter = world.start(plays, "timeout_ms = 2500").unwrap();
        let began = Instant::now();
        let fault = adapter.overview("anything").unwrap_err();
        let took = began.elapsed();
        assert_eq!((fault.kind, fault.ends), (kind, true), "{plays}: {fault}");
        assert!(took < Duration::from_secs(5), "{plays}: {took:?}");
        drop(adapter);
        assert!(began.elapsed() < Duration::from_secs(8), "{plays}");
        for id in ids_of(&world) {
            assert!(is_gone(id), "{plays}: {id}");
        }
    }
}

#[test]
fn what_a_program_started_ends_with_it() {
    let world = World::new();
    let adapter = world.start("leaves-a-child", "").unwrap();
    let ids = ids_of(&world);
    assert!(ids.iter().all(|id| kill(Pid::from_raw(*id), None).is_ok()));
    drop(adapter);
    assert!(ids.into_iter().all(is_gone));
}

#[test]
fn only_the_very_file_that_was_allowed_is_started() {
    use std::os::unix::fs::{PermissionsExt as _, symlink};

    let world = World::new();
    let (program, digest) = script(world.temp.path(), "a-reader");
    let link = world.temp.path().join("a-link");
    symlink(&program, &link).unwrap();
    let (open, _) = script(world.temp.path(), "open");
    let of_open = Digest::of(&fs::read(&open).unwrap());
    fs::set_permissions(&open, fs::Permissions::from_mode(0o775)).unwrap();
    let absent = world.temp.path().join("absent");
    for (file, digest, told) in [
        (
            &program,
            Digest::of(b"other"),
            "yw code adapters allow reader",
        ),
        (&link, digest, "is a link"),
        (&open, of_open, "others may write"),
        (&absent, digest, "is not there"),
    ] {
        let fault = refusal(world.start_as(file, digest, ""));
        assert_eq!(fault.kind, FaultKind::Missing, "{fault}");
        assert!(fault.detail.contains(told), "{fault}");
    }
}

#[test]
fn a_script_of_the_checkout_is_run_only_when_the_entry_trusts_the_checkout() {
    let world = World::new();
    let (program, digest) = interpreter(world.temp.path(), &world.root());
    let ran = world.root().join("tools/ran");
    let argument = "arguments = [\"tools/guide.sh\"]";
    refusal(world.start_as(&program, digest, argument));
    assert!(!ran.exists(), "what the branch holds was run");

    let trusted = format!("{argument}\ntrust_checkout = true");
    world.start_as(&program, digest, &trusted).unwrap();
    assert!(ran.exists());
}

#[test]
fn a_language_server_runs_only_where_its_entry_trusts_the_checkout() {
    let world = World::new();
    let server = "kind = \"language-server\"\noperations = [\"definition\", \"references\"]\n\
                  initialization = { macros = false }";
    let fault = refusal(world.start("a-server", server));
    assert_eq!(fault.kind, FaultKind::Missing);
    assert!(fault.detail.contains("trust_checkout"), "{fault}");

    let trusted = format!("{server}\ntrust_checkout = true");
    let mut adapter = world.start("a-server", &trusted).unwrap();
    // It is busy twice before it answers.
    let located = ask(adapter.as_mut(), Operation::Definition).unwrap();
    let at = |line, column| StatedPlace::LineAndColumn {
        place: Place { line, column },
        encoding: Encoding::Utf16,
    };
    let target = StatedLocation {
        path: API_PATH.to_owned(),
        digest: None,
        at: at(2, 10),
    };
    assert_eq!(located.locations, [target]);

    let located = ask(adapter.as_mut(), Operation::References).unwrap();
    let paths = located.locations.iter().map(|one| one.path.as_str());
    let paths: Vec<_> = paths.collect();
    assert_eq!(paths, ["client.php", "file:///elsewhere/client.php"]);
    assert_eq!(located.locations[0].at, at(2, 30));
}

#[test]
fn a_language_server_that_cannot_do_what_it_is_allowed_for_is_not_used() {
    let lines = "kind = \"language-server\"\ntrust_checkout = true\n\
                 operations = [\"definition\", \"implementations\"]\n\
                 initialization = { macros = false }";
    let fault = refusal(World::new().start("a-server", lines));
    assert!(fault.detail.contains("implementations"), "{fault}");
}

#[test]
fn a_language_server_is_not_asked_while_it_reads_the_checkout() {
    let lines = "kind = \"language-server\"\ntrust_checkout = true\nstart_ms = 1500\n\
                 operations = [\"definition\"]\ninitialization = { macros = false }";
    let fault = refusal(World::new().start("a-server-at-work", lines));
    assert_eq!(fault.kind, FaultKind::Silent);
    assert!(fault.detail.contains("start_ms"), "{fault}");
}
