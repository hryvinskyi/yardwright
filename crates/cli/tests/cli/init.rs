//! `yw init` in a project of a machine without a server.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::SystemTime;

use serde_json::{Value, json};
use tempfile::TempDir;

use crate::support::{git, json, status, text, write, write_program};

/// A person's home, with a project in it.
struct Desk {
    root: TempDir,
}

impl Desk {
    /// A home with the `files` in the folder `widgets`, which is no repository.
    fn new(files: &[(&str, &str)]) -> Self {
        let desk = Self {
            root: TempDir::new().unwrap(),
        };
        for folder in ["programs", "home/widgets"] {
            fs::create_dir_all(desk.at(folder)).unwrap();
        }
        for (name, text) in files {
            write(&desk.project(), name, text);
        }
        desk
    }

    /// The same with the folder as a repository of git.
    fn repository(files: &[(&str, &str)]) -> Self {
        let desk = Self::new(files);
        git(&desk.project(), &["init", "--quiet"]);
        desk
    }

    fn at(&self, name: &str) -> PathBuf {
        self.root.path().join(name)
    }

    fn project(&self) -> PathBuf {
        self.at("home/widgets")
    }

    /// Puts the program `name` on the machine, which leaves the file `started` when it is started.
    fn has_program(&self, name: &str) {
        let started = self.at("started");
        let script = format!("touch '{}'", started.display());
        write_program(&self.at("programs").join(name), &script);
    }

    /// `yw init` with these `arguments` in the project.
    fn init(&self, arguments: &[&str]) -> Output {
        let path = format!("{}:/usr/bin:/bin", self.at("programs").display());
        Command::new(env!("CARGO_BIN_EXE_yw"))
            .arg("init")
            .args(arguments)
            .current_dir(self.project())
            .env_clear()
            .env("HOME", self.at("home"))
            .env("PATH", path)
            .output()
            .unwrap()
    }

    /// What `yw init --look` found.
    fn found(&self) -> Value {
        let looked = self.init(&["--look", "--json"]);
        assert_eq!(status(&looked), 0);
        json(&looked)
    }

    /// What `yw init --look` says, with these `more` arguments.
    fn said(&self, more: &[&str]) -> String {
        let arguments: Vec<&str> = ["--look"].iter().chain(more).copied().collect();
        let looked = self.init(&arguments);
        assert_eq!(status(&looked), 0);
        text(&looked.stdout)
    }
}

/// Everything below `folder`, with when it was changed and what is in it.
fn all_in(folder: &Path) -> BTreeMap<PathBuf, (SystemTime, Vec<u8>)> {
    let mut all = BTreeMap::new();
    let mut folders = vec![folder.to_owned()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            let about = path.symlink_metadata().unwrap();
            let text = about.is_file().then(|| fs::read(&path).unwrap());
            if about.is_dir() {
                folders.push(path.clone());
            }
            all.insert(path, (about.modified().unwrap(), text.unwrap_or_default()));
        }
    }
    all
}

/// The `key` of each entry of a `list`.
fn each<'a>(list: &'a Value, key: &str) -> Vec<&'a Value> {
    list.as_array()
        .unwrap()
        .iter()
        .map(|one| &one[key])
        .collect()
}

const RUST: (&str, &str) = ("Cargo.toml", "[package]\nname = \"widgets\"\n");

const PHP: (&str, &str) = (
    "composer.json",
    "{\"scripts\": {\"test\": \"phpunit\", \"phpstan\": \"phpstan analyse\"}}",
);

const WEB: (&str, &str) = (
    "web/package.json",
    "{\n  \"scripts\": {\n    \"test\": \"node --test\"\n  }\n}\n",
);

#[test]
fn a_look_names_the_parts_of_a_project_and_the_commands_that_would_judge_its_work() {
    let desk = Desk::repository(&[RUST, WEB, ("engine/step.zig", ""), ("Makefile", "")]);
    desk.has_program("cargo");
    let found = desk.found();
    let top = fs::canonicalize(desk.project()).unwrap();
    assert_eq!(found["folder"], json!(top));
    assert_eq!(found["settings"], json!(top.join(".git/yw/run.toml")));
    assert_eq!(found["has_settings"], false);
    assert_eq!(each(&found["components"], "root"), ["", "web"]);
    assert_eq!(
        found["uncovered"],
        json!([{"extension": "zig", "files": 1}])
    );
    assert_eq!(each(&found["not_read"]["files"], "file"), ["Makefile"]);
    let of_web = found["proposals"].as_array().unwrap();
    let of_web = of_web.iter().find(|one| one["id"] == "check:web:npm:test");
    assert_eq!(
        *of_web.unwrap(),
        json!({
            "id": "check:web:npm:test",
            "root": "web",
            "kind": "npm",
            "name": "test",
            "commands": [{"text": "cd web && npm run test", "program": "npm", "is_here": false}],
            "runs": [{"text": "node --test", "more": 0}],
            "said_by": [{"file": "web/package.json", "line": 3}],
            "certainty": "named",
            "in_workflow": false,
            "part": "checks",
            "row": "web-test",
            "stands": "new",
            "is_marked": true,
        })
    );

    let said = desk.said(&[]);
    for sentence in [
        "[x] cargo test",
        "npm is not on this machine",
        "1 file *.zig",
        "Nothing was written.",
    ] {
        assert!(said.contains(sentence), "{sentence}");
    }
    assert!(!said.contains("cargo is not on this machine"));
}

#[test]
fn a_look_starts_nothing_of_the_project_and_changes_no_file() {
    let desk = Desk::repository(&[PHP, WEB, (".gitattributes", "* filter=own\n")]);
    for program in ["composer", "npm", "phpunit", "node", "own"] {
        desk.has_program(program);
    }
    for (key, value) in [
        ("core.fsmonitor", "own"),
        ("filter.own.clean", "own"),
        ("filter.own.process", "own"),
    ] {
        git(&desk.project(), &["config", key, value]);
    }
    let before = all_in(&desk.at("home"));
    let found = desk.found();
    assert_eq!(each(&found["components"], "kind"), ["composer", "npm"]);
    assert!(before == all_in(&desk.at("home")));
    assert!(!desk.at("started").exists());
}

#[test]
fn a_folder_without_a_project_is_looked_at_too() {
    let desk = Desk::new(&[]);
    let found = desk.found();
    assert_eq!(found["is_repository"], false);
    assert_eq!(found["settings"], Value::Null);
    assert_eq!(found["proposals"], json!([]));
    let said = desk.said(&[]);
    for sentence in [
        "It is no git repository",
        "Nothing in the project says how the work is judged.",
    ] {
        assert!(said.contains(sentence), "{sentence}");
    }
}

#[test]
fn a_look_tells_what_the_run_settings_hold_already() {
    let desk = Desk::repository(&[PHP]);
    let settings = desk.project().join(".git/yw");
    write(
        &settings,
        "run.toml",
        "[[run.checks]]\nname = \"units\"\ncommand = \"composer run-script test\"\n",
    );
    let found = desk.found();
    let stands = each(&found["proposals"], "stands");
    let rows = each(&found["proposals"], "row");
    let there = rows.iter().position(|row| **row == "units").unwrap();
    assert_eq!(stands[there], "there");
    assert!(stands.contains(&&json!("new")));
    assert!(!each(&found["proposals"], "is_marked").contains(&&json!(true)));
    assert!(!desk.said(&[]).contains("composer run-script test"));
    assert!(desk.said(&["--all"]).contains("composer run-script test"));

    write(&settings, "init.toml", "version = 2\n");
    let looked = desk.init(&["--look"]);
    assert_eq!(status(&looked), 0);
    assert!(text(&looked.stderr).contains("init.toml"));

    write(&settings, "run.toml", "[run]\n");
    let looked = desk.init(&["--look", "--json"]);
    assert_eq!(status(&looked), 2);
    assert_eq!(json(&looked)["error"]["code"], "invalid_run_settings");
}

#[test]
fn a_repository_that_git_refuses_is_not_looked_at_in_another_way() {
    let desk = Desk::new(&[RUST, (".git", "gitdir: elsewhere\n")]);
    let looked = desk.init(&["--look", "--json"]);
    assert_eq!(status(&looked), 2);
    assert_eq!(json(&looked)["error"]["code"], "no_look");
}

#[test]
fn no_name_in_a_project_reaches_the_terminal_with_what_a_terminal_obeys() {
    let desk = Desk::repository(&[RUST]);
    let inside = desk.project().join("b\u{202e}\u{1b}[31m");
    fs::create_dir(&inside).unwrap();
    git(&inside, &["init", "--quiet"]);
    let said = desk.said(&[]);
    assert!(said.contains("another repository"));
    assert!(!said.contains(['\u{1b}', '\u{202e}']));
}
