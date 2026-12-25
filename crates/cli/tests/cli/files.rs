//! The files of an item from the command line: attached, read, removed, and sent with a note.

use std::path::{Path, PathBuf};
use std::process::Output;

use serde_json::Value;

use crate::support::{API_REMOTE, Setup, json, status, text};

/// Bob in a checkout, with an item he created.
struct Desk {
    setup: Setup,
    api: PathBuf,
    item: String,
}

impl Desk {
    fn new() -> Self {
        let setup = Setup::new();
        let api = setup.checkout("api", Some("api"), API_REMOTE);
        let mut desk = Self {
            setup,
            api,
            item: String::new(),
        };
        let made = json(&desk.run(&["new", "Refund rounding", "--json"]));
        desk.item = made["item"]["id"].to_string();
        desk
    }

    fn run(&self, args: &[&str]) -> Output {
        let mut yw = self.setup.yw(&self.setup.bob, &self.api);
        yw.args(args).output().unwrap()
    }

    /// Writes files that hold their own names.
    fn write(&self, names: &[&str]) {
        for name in names {
            std::fs::write(self.api.join(name), name).unwrap();
        }
    }

    /// `yw note` with these files, on the item.
    fn note(&self, says: &str, names: &[&str]) -> Output {
        let mut args = vec!["note", &self.item, says];
        for name in names {
            args.extend(["--attach", name]);
        }
        self.run(&args)
    }

    /// The paths of the item's files and notes on the server.
    fn path(&self, what: &str) -> String {
        format!("/v1/items/{}/{what}", self.item)
    }

    /// What the item holds.
    fn context(&self) -> Value {
        json(&self.run(&["item", &self.item, "--json"]))["context"].clone()
    }

    /// How many files of the item, its notes and its drafts are asked for to be removed.
    fn taken_back(&self) -> usize {
        let log = self.setup.server.request_log();
        let start = format!("DELETE {}/", self.path("files"));
        let taken = log.iter().filter(|request| request.starts_with(&start));
        taken
            .filter(|request| request.lines().next().unwrap().ends_with("?draft=true"))
            .count()
    }
}

#[test]
fn what_a_refused_note_sent_ahead_is_taken_back() {
    let desk = Desk::new();
    desk.write(&["before.txt", "after.txt"]);
    let both = ["before.txt", "after.txt"];

    desk.setup.server.refuse_once("POST", &desk.path("notes"));
    let refused = desk.note("Half even.", &both);
    assert_ne!(status(&refused), 0, "{}", text(&refused.stdout));
    assert_eq!(desk.taken_back(), 2);

    // The second file is refused, so the first one goes back too.
    std::fs::write(desk.api.join("empty.txt"), "").unwrap();
    let refused = desk.note("Half even.", &["before.txt", "empty.txt"]);
    let error = text(&refused.stderr);
    assert!(error.contains("empty.txt: "), "{error}");
    assert_eq!(desk.taken_back(), 3);

    let noted = desk.note("Half even.", &both);
    assert_eq!(status(&noted), 0, "{}", text(&noted.stderr));
    assert_eq!(desk.taken_back(), 3, "what a note shows stays");
    let context = desk.context();
    assert_eq!(context["notes"].as_array().unwrap().len(), 1, "{context}");
    let files = context["notes"][0]["files"].as_array().unwrap();
    assert_eq!(files.len(), 2, "{context}");
}

#[test]
fn a_note_with_more_files_than_it_may_show_is_refused_before_one_is_sent() {
    let desk = Desk::new();
    let names: Vec<String> = (0..11).map(|n| format!("{n}.txt")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    desk.write(&names);
    let refused = desk.note("Seen.", &names);
    let error = text(&refused.stderr);
    assert!(error.contains("at most 10 files"), "{error}");
    assert_eq!(desk.setup.server.requests_to(&desk.path("files")), 0);
}

#[test]
fn a_command_run_again_after_a_lost_answer_makes_nothing_twice() {
    let desk = Desk::new();
    desk.write(&["steps.txt"]);
    let server = &desk.setup.server;
    let add = ["file", "add", &desk.item, "steps.txt"];
    server.refuse_response_once("POST", &desk.path("files"));
    assert_ne!(status(&desk.run(&add)), 0);
    let again = desk.run(&add);
    assert_eq!(status(&again), 0, "{}", text(&again.stderr));
    let says = text(&again.stdout);
    let once = "attached once, by this command or by the same one before";
    assert!(says.contains(once), "{says}");

    server.refuse_response_once("POST", &desk.path("notes"));
    assert_ne!(status(&desk.note("Seen.", &["steps.txt"])), 0);
    let again = desk.note("Seen.", &["steps.txt"]);
    assert_eq!(status(&again), 0, "{}", text(&again.stderr));
    let says = text(&again.stdout);
    let once = "written once, by this command or by the same one before";
    assert!(says.contains(once), "{says}");
    let context = desk.context();
    assert_eq!(context["files"].as_array().unwrap().len(), 1, "{context}");
    assert_eq!(context["notes"].as_array().unwrap().len(), 1, "{context}");
    let shown = context["notes"][0]["files"].as_array().unwrap();
    assert_eq!(shown.len(), 1, "{context}");

    // Another note with the same file is another note, also when it says the same and shows one file
    // more, and one without files is never taken for an earlier one that says the same.
    assert_eq!(status(&desk.note("Seen twice.", &["steps.txt"])), 0);
    desk.write(&["after.txt"]);
    let more = desk.note("Seen.", &["steps.txt", "after.txt"]);
    assert_eq!(status(&more), 0, "{}", text(&more.stderr));
    assert_eq!(status(&desk.note("Seen.", &[])), 0);
    assert_eq!(status(&desk.note("Seen.", &[])), 0);
    let notes = desk.context()["notes"].as_array().unwrap().len();
    assert_eq!(notes, 5);
}

#[test]
fn a_note_that_changed_since_is_not_taken_for_the_one_sent_again() {
    let desk = Desk::new();
    desk.write(&["steps.txt"]);
    let written = |says: &str| {
        let noted = desk.note(says, &["steps.txt"]);
        assert_eq!(status(&noted), 0, "{}", text(&noted.stderr));
        let context = desk.context();
        let mut notes = context["notes"].as_array().unwrap().iter();
        notes.find(|note| note["text"] == says).unwrap().clone()
    };
    let refused = |says: &str| {
        let again = desk.note(says, &["steps.txt"]);
        assert_eq!(status(&again), 1, "{}", text(&again.stdout));
        let error = text(&again.stderr);
        assert!(
            error.contains("changed since; nothing was added"),
            "{error}"
        );
    };

    let edited = written("Seen.")["id"].to_string();
    let edit = desk.run(&["note", &desk.item, "--edit", &edited, "Seen twice."]);
    assert_eq!(status(&edit), 0, "{}", text(&edit.stderr));
    refused("Seen.");
    assert_eq!(desk.taken_back(), 0, "what a note shows stays");

    let file = written("Fixed.")["files"][0]["id"].to_string();
    let removed = desk.run(&["file", "remove", &desk.item, &file]);
    assert_eq!(status(&removed), 0, "{}", text(&removed.stderr));
    // What was sent for it goes back, also when the server does not say what the note shows.
    desk.setup.server.refuse_once("GET", &desk.path("files"));
    assert_eq!(status(&desk.note("Fixed.", &["steps.txt"])), 3);
    assert_eq!(desk.taken_back(), 1);
    refused("Fixed.");
    assert_eq!(desk.taken_back(), 2);
    let notes = desk.context()["notes"].clone();
    assert_eq!(notes.as_array().unwrap().len(), 2, "{notes}");
}

#[test]
fn every_file_of_an_item_is_listed_with_the_note_it_stands_on() {
    let desk = Desk::new();
    let list = ["file", "list", &desk.item];
    let none = text(&desk.run(&list).stdout);
    assert_eq!(none.trim(), format!("#{} has no files.", desk.item));

    desk.write(&["steps.txt", "after.txt"]);
    assert_eq!(
        status(&desk.run(&["file", "add", &desk.item, "steps.txt"])),
        0
    );
    assert_eq!(status(&desk.note("Seen.", &["after.txt"])), 0);
    let context = desk.context();
    let (own, note) = (&context["files"][0]["id"], &context["notes"][0]);
    let shown = &note["files"][0]["id"];
    let listed = text(&desk.run(&list).stdout);
    assert_eq!(
        listed.lines().collect::<Vec<_>>(),
        [
            format!("Attached by bob: file {own}, steps.txt (9 bytes)"),
            format!(
                "Attached by bob on note {}: file {shown}, after.txt (9 bytes)",
                note["id"]
            ),
        ]
    );

    // The files an answer leaves out are named by this command.
    let long = "f".repeat(180);
    for n in 0..45 {
        let name = format!("{n}{long}.txt");
        desk.write(&[&name]);
        assert_eq!(status(&desk.run(&["file", "add", &desk.item, &name])), 0);
    }
    let shown = text(&desk.run(&["item", &desk.item]).stdout);
    let hint = format!(
        " files left out; yw file list {} shows every one)",
        desk.item
    );
    assert!(shown.contains(&hint), "{shown}");
}

#[test]
fn a_file_is_written_under_a_name_that_names_no_other_place() {
    let desk = Desk::new();
    std::fs::create_dir(desk.api.join("read")).unwrap();
    for (name, local) in [
        ("C:notes?.txt.", "C_notes_.txt._"),
        ("aux.log", "_aux.log"),
        ("console.log", "console.log"),
    ] {
        // Not every system can have a file of these names, so another program attaches them.
        let made = desk.setup.server.attach_as(
            &desk.setup.alice,
            desk.item.parse().unwrap(),
            name,
            b"Mine.",
        );
        let file = made.unwrap().to_string();
        let got = desk.run(&["file", "get", &desk.item, &file, "--to", "read"]);
        assert_eq!(status(&got), 0, "{}", text(&got.stderr));
        let written = desk.api.join("read").join(local);
        assert_eq!(std::fs::read(written).unwrap(), b"Mine.", "{name}");
    }
}

#[test]
fn files_are_attached_read_and_removed_and_none_is_written_over() {
    let setup = Setup::new();
    let api = setup.checkout("api", Some("api"), API_REMOTE);
    let run = |person, args: &[&str]| setup.yw(person, &api).args(args).output().unwrap();
    let says = |person, args: &[&str]| {
        let out = run(person, args);
        assert_eq!(status(&out), 0, "{args:?}: {}", text(&out.stderr));
        text(&out.stdout).trim().to_owned()
    };
    let refused = |person, args: &[&str]| {
        let out = run(person, args);
        assert_ne!(status(&out), 0, "{args:?}: {}", text(&out.stdout));
        text(&out.stderr)
    };
    let (alice, bob) = (&setup.alice, &setup.bob);
    let made = run(alice, &["new", "Refund rounding", "--json"]);
    let item = json(&made)["item"]["id"].to_string();
    let totals = vec![b'7'; 2048];
    std::fs::write(api.join("totals.csv"), &totals).unwrap();
    std::fs::write(api.join("steps.txt"), "Open the refund.").unwrap();

    let both = run(
        alice,
        &["file", "add", &item, "totals.csv", "steps.txt", "--json"],
    );
    let ids: Vec<String> = (json(&both)["files"].as_array().unwrap().iter())
        .map(|file| file["id"].to_string())
        .collect();
    let [totals_id, steps_id] = ids.as_slice() else {
        panic!("{ids:?}");
    };
    let shown = says(bob, &["item", &item]);
    for line in [
        format!("\nAttached by alice: file {totals_id}, totals.csv (2 KB)"),
        format!("\nAttached by alice: file {steps_id}, steps.txt (16 bytes)"),
        format!("\nRead a file: yw file get {item} <file> --to <path>"),
    ] {
        assert!(shown.contains(&line), "{line}: {shown}");
    }

    std::fs::create_dir(api.join("read")).unwrap();
    let get = ["file", "get", &item, totals_id, "--to", "read"];
    assert_eq!(
        says(bob, &get),
        format!(
            "Wrote file {totals_id}, totals.csv (2 KB) to {}.",
            Path::new("read").join("totals.csv").display()
        )
    );
    let written = api.join("read").join("totals.csv");
    assert_eq!(std::fs::read(&written).unwrap(), totals);
    std::fs::write(&written, "Mine.").unwrap();
    let there = refused(bob, &get);
    assert!(there.contains("is there already"), "{there}");
    assert_eq!(std::fs::read(&written).unwrap(), b"Mine.");
    says(
        bob,
        &["file", "get", &item, steps_id, "--to", "read/first.txt"],
    );
    assert_eq!(
        std::fs::read(api.join("read").join("first.txt")).unwrap(),
        b"Open the refund."
    );

    let remove = ["file", "remove", &item, totals_id];
    let theirs = refused(bob, &remove);
    assert!(
        theirs.contains("Only the member who attached a file, or an admin, removes it"),
        "{theirs}"
    );
    assert_eq!(
        says(alice, &remove),
        format!("Removed file {totals_id} from #{item}.")
    );
    assert_eq!(
        says(alice, &remove),
        format!("Nothing changed: #{item} has no file {totals_id}.")
    );
    let gone = refused(bob, &["file", "get", &item, totals_id, "--to", "again.csv"]);
    assert!(
        gone.contains(&format!("has no file {totals_id}; yw file list {item}")),
        "{gone}"
    );
    assert!(!api.join("again.csv").exists());
}

#[test]
fn a_file_no_server_takes_stops_the_command_before_anything_is_sent() {
    let setup = Setup::new();
    let api = setup.checkout("api", Some("api"), API_REMOTE);
    let run = |args: &[&str]| setup.yw(&setup.alice, &api).args(args).output().unwrap();
    let item = json(&run(&["new", "Refund rounding", "--json"]))["item"]["id"].to_string();
    std::fs::write(api.join("steps.txt"), "Open the refund.").unwrap();
    std::fs::write(api.join("empty.txt"), "").unwrap();
    let large = std::fs::File::create(api.join("large.bin")).unwrap();
    large.set_len(10 * 1024 * 1024 + 1).unwrap();
    std::fs::create_dir(api.join("logs")).unwrap();

    for (path, says) in [
        ("large.bin", "a file is at most 10 MB"),
        ("logs", "logs is not a file"),
        ("missing.txt", "missing.txt cannot be read"),
    ] {
        for command in [
            &["file", "add", &item, "steps.txt", path][..],
            &[
                "note",
                &item,
                "Seen.",
                "--attach",
                "steps.txt",
                "--attach",
                path,
            ],
        ] {
            let out = run(command);
            assert_ne!(status(&out), 0, "{command:?}");
            let error = text(&out.stderr);
            assert!(error.contains(says), "{command:?}: {error}");
        }
    }
    let shown = json(&run(&["item", &item, "--json"]));
    assert_eq!(shown["context"]["files"], serde_json::json!([]), "{shown}");
    assert_eq!(shown["context"]["notes"], serde_json::json!([]), "{shown}");

    let half = run(&["file", "add", &item, "steps.txt", "empty.txt"]);
    assert_ne!(status(&half), 0);
    let (out, error) = (text(&half.stdout), text(&half.stderr));
    assert!(out.contains("steps.txt (16 bytes) to #"), "{out}");
    assert!(error.contains("empty.txt: "), "{error}");
}

#[test]
fn a_note_is_sent_with_the_files_it_shows() {
    let setup = Setup::new();
    let api = setup.checkout("api", Some("api"), API_REMOTE);
    let run = |args: &[&str]| setup.yw(&setup.bob, &api).args(args).output().unwrap();
    let item = json(&run(&["new", "Refund rounding", "--json"]))["item"]["id"].to_string();
    std::fs::write(api.join("before.txt"), "10.004").unwrap();
    std::fs::write(api.join("after.txt"), "10.00").unwrap();

    let noted = run(&[
        "note",
        &item,
        "Half even.",
        "--attach",
        "before.txt",
        "--attach",
        "after.txt",
    ]);
    assert_eq!(status(&noted), 0, "{}", text(&noted.stderr));
    let context = &json(&run(&["item", &item, "--json"]))["context"];
    assert_eq!(context["files"], serde_json::json!([]), "{context}");
    let names: Vec<&str> = (context["notes"][0]["files"].as_array().unwrap().iter())
        .map(|file| file["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["before.txt", "after.txt"]);

    let shown = text(&run(&["item", &item]).stdout);
    assert!(shown.contains(": Half even.\n    with file "), "{shown}");
    assert!(shown.contains(", after.txt (5 bytes)\n"), "{shown}");
    assert!(
        shown.contains(&format!("Read a file: yw file get {item} <file>")),
        "{shown}"
    );
}
