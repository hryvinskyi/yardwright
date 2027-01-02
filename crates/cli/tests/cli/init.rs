//! `yw init` in a project of a machine without a server.

use std::collections::BTreeMap;
use std::fs::{self, Permissions};
use std::os::unix::fs::{PermissionsExt as _, symlink};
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

    /// Puts the extension `example.zig` into the `folder`, which can do these `operations` and whose program
    /// does what the `script` says once it has kept what it was asked. Its manifest.
    fn has_extension(&self, folder: &str, operations: &str, script: &str) -> String {
        let folder = self.at(folder);
        let manifest = format!(
            "contract = 1\nid = \"example.zig\"\nversion = \"1.4.0\"\nprotocols = [1]\n\
             program = \"look\"\noperations = [\"{operations}\"]\n"
        );
        write(&folder, "extension.toml", &manifest);
        // The list of the files is gone after the call.
        let keeps = r#"cat > asked
tr '\0' '\n' < "$(sed 's/.*"files":"\([^"]*\)".*/\1/' asked)" > names"#;
        write_program(&folder.join("look"), &format!("{keeps}\n{script}"));
        let manifest = folder.join("extension.toml");
        manifest.to_str().unwrap().to_owned()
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
    let answer = text(&desk.init(&["--look", "--json"]).stdout);
    assert!(answer.contains("\\u202e"), "{answer}");
    assert!(!answer.contains('\u{202e}'));
}

/// The script of an extension that answers with this `result`.
fn answers(result: &Value) -> String {
    let answer = json!({ "jsonrpc": "2.0", "id": "1", "result": result });
    format!("echo '{answer}'")
}

#[test]
fn an_extension_adds_by_its_name_what_yw_does_not_know_and_only_a_person_takes_it() {
    let desk = Desk::repository(&[PHP, ("build.zig", ""), ("engine/step.zig", "")]);
    let check = |name: &str, file: &str| {
        json!({
            "stage": "check", "kind": "zig", "name": name, "commands": [format!("zig build {name}")],
            "file": file, "line": 7, "certainty": "named",
        })
    };
    let result = json!({
        "components": [{ "kind": "zig", "file": "build.zig", "covers": ["zig"] }],
        "commands": [check("test", "build.zig"), check("bench", "bench.zig")],
    });
    let manifest = desk.has_extension("zig", "discover", &answers(&result));
    let alone = desk.found();
    assert_eq!(each(&alone["uncovered"], "extension"), ["zig"]);

    let asking = ["--look", "--json", "--extension", &manifest];
    let found = json(&desk.init(&asking));
    let reader = json!({
        "id": "example.zig", "version": "1.4.0", "components": 1, "commands": 2, "left_out": 1,
    });
    assert_eq!(found["extensions"], json!([reader]));
    assert_eq!(found["uncovered"], json!([]));
    let own = alone["proposals"].as_array().unwrap();
    let (first, told) = found["proposals"].as_array().unwrap().split_at(own.len());
    assert_eq!(first, own);
    assert_eq!(each(&json!(told), "id"), ["example.zig/check:.:zig:test"]);
    assert_eq!(each(&json!(told), "by"), ["example.zig"]);
    assert_eq!(each(&json!(told), "is_marked"), [false]);

    let asked: Value = serde_json::from_slice(&fs::read(desk.at("zig/asked")).unwrap()).unwrap();
    let top = fs::canonicalize(desk.project()).unwrap();
    assert_eq!(asked["params"]["tree"], json!(top));
    let names = fs::read_to_string(desk.at("zig/names")).unwrap();
    assert_eq!(names, "build.zig\ncomposer.json\nengine/step.zig\n");

    let said = text(&desk.init(&["--look", "--extension", &manifest]).stdout);
    for line in [
        "  example.zig 1.4.0 told of 1 component and 2 commands; 1 of them left out",
        "  the top: zig, build.zig; told by example.zig",
        "        told by example.zig, build.zig:7",
    ] {
        assert!(said.contains(line), "{said}");
    }

    let settings = desk.project().join(".git/yw/run.toml");
    assert_eq!(status(&desk.init(&["--yes", "--extension", &manifest])), 0);
    assert!(!fs::read_to_string(&settings).unwrap().contains("zig"));
    let take = ["--take", "example.zig/check:.:zig:test"];
    let taken = desk.init(&[&["--yes", "--extension", &manifest], &take[..]].concat());
    assert_eq!(status(&taken), 0);
    let written = fs::read_to_string(&settings).unwrap();
    assert!(
        written.contains("command = \"zig build test\""),
        "{written}"
    );
}

#[test]
fn an_extension_that_fails_takes_nothing_from_the_look_and_one_that_cannot_be_used_is_not_asked() {
    let desk = Desk::repository(&[PHP]);
    let alone = desk.found();
    let failing = desk.has_extension("zig", "discover", "echo 'No list of builds.' >&2; exit 3");
    let looked = desk.init(&["--look", "--json", "--extension", &failing]);
    assert_eq!(status(&looked), 0);
    let mut found = json(&looked);
    let asked = found.as_object_mut().unwrap().remove("extensions").unwrap();
    assert_eq!(found, alone);
    assert_eq!(asked[0]["errors"], "No list of builds.\n");
    assert!(asked[0]["why"].as_str().unwrap().contains('3'), "{asked}");

    let judges = desk.has_extension("judges", "check", "");
    let inside = desk.has_extension("home/widgets/zig", "discover", "");
    let unfit: [&[&str]; 4] = [
        &["--extension", &judges],
        &["--extension", &inside],
        &["--extension", "yw.headers"],
        &["--extension", &failing, "--extension", &failing],
    ];
    fs::remove_file(desk.at("zig/asked")).unwrap();
    for extensions in unfit {
        let refused = desk.init(&[&["--look", "--json"], extensions].concat());
        assert_eq!(status(&refused), 2);
        assert_eq!(json(&refused)["error"]["code"], "extension_unfit");
    }
    for folder in ["zig", "judges", "home/widgets/zig"] {
        assert!(!desk.at(folder).join("asked").exists(), "{folder}");
    }
}

/// Whether only the user who has the file can read or change it.
fn is_private(path: &Path) -> bool {
    fs::metadata(path).unwrap().permissions().mode() & 0o077 == 0
}

#[test]
fn what_a_person_agrees_to_is_written_once() {
    let desk = Desk::repository(&[RUST, WEB]);
    let project = desk.project();
    git(&project, &["config", "user.name", "Alice"]);
    git(&project, &["config", "user.email", "alice@example.com"]);
    git(
        &project,
        &["commit", "--quiet", "--allow-empty", "-m", "Begin"],
    );
    let theirs = "https://git.example.com/widgets.git";
    git(&project, &["remote", "add", "upstream", theirs]);
    git(
        &project,
        &["update-ref", "refs/remotes/upstream/trunk", "HEAD"],
    );
    let trunk = [
        "symbolic-ref",
        "refs/remotes/upstream/HEAD",
        "refs/remotes/upstream/trunk",
    ];
    git(&project, &trunk);
    let before = all_in(&desk.at("home"));
    let unasked = desk.init(&[]);
    assert_eq!(status(&unasked), 2);
    assert!(text(&unasked.stderr).contains("+ checks, web-test: cd web && npm run test"));
    assert!(before == all_in(&desk.at("home")));

    let made = desk.init(&["--yes", "--json"]);
    assert_eq!(status(&made), 0, "{}", text(&made.stderr));
    let made = json(&made);
    assert_eq!(made["is_written"], true);
    assert_eq!(made["base"], "upstream/trunk");
    let rows = each(&made["changes"], "row");
    assert!(rows.contains(&&json!("web-test")));
    let kept = ["run.toml", "init.toml"].map(|name| project.join(".git/yw").join(name));
    assert!(kept.iter().all(|path| is_private(path)));
    let found = desk.found();
    assert_eq!(found["has_settings"], true);
    let there = each(&found["proposals"], "stands");
    let there = there.iter().filter(|stands| **stands == "there").count();
    assert_eq!(there, rows.len());

    // The same command is named in another place too.
    write(
        &project,
        ".github/workflows/ci.yml",
        "jobs:\n  tests:\n    steps:\n      - run: cargo test\n",
    );
    let texts = || kept.each_ref().map(|path| fs::read(path).unwrap());
    let written = texts();
    let again = desk.init(&["--yes", "--json"]);
    assert_eq!(status(&again), 0);
    assert_eq!(json(&again)["is_written"], false);
    assert!(written == texts());
}

#[test]
fn the_settings_that_are_there_follow_the_project_only_where_it_changed() {
    let desk = Desk::repository(&[WEB]);
    let settings = desk.project().join(".git/yw");
    let own = "# Mine.\n[run]\nbase = \"main\"\n";
    let checks = |command: &str| {
        format!("{own}[[run.checks]]\nname = \"web-test\" # Fast.\ncommand = \"{command}\"\n")
    };
    write(&settings, "run.toml", &checks("cd web && npm run test"));
    let id = "check:web:npm:test";
    assert_eq!(status(&desk.init(&["--take", id, "--yes"])), 0);
    write(&desk.project(), "web/yarn.lock", "");
    let said = desk.init(&["--yes"]);
    assert_eq!(status(&said), 0, "{}", text(&said.stderr));
    let text_now = fs::read_to_string(settings.join("run.toml")).unwrap();
    assert_eq!(text_now, checks("cd web && yarn run test"));
}

#[test]
fn a_command_that_the_project_leaves_open_is_written_as_the_person_says_it() {
    let desk = Desk::repository(&[
        (
            "a=b/package.json",
            "{\"scripts\": {\"test\": \"node --test\"}}",
        ),
        ("a=b/package-lock.json", "{}"),
        ("a=b/yarn.lock", ""),
    ]);
    let settings = desk.project().join(".git/yw/run.toml");
    let theirs = "https://git.example.com/widgets.git";
    for (added, advice) in [
        (None, "a run that only answers can begin"),
        (Some("upstream"), "base = \"upstream/<branch>\""),
        (Some("mirror"), "none of the remotes mirror, upstream"),
        (
            Some("origin"),
            "Runs begin from origin/main then, if origin has that branch",
        ),
    ] {
        if let Some(name) = added {
            git(&desk.project(), &["remote", "add", name, theirs]);
        }
        let unasked = text(&desk.init(&["--check", "lines=wc -l README.md"]).stderr);
        assert!(unasked.contains(advice), "{added:?}: {unasked}");
    }
    let hidden = "refs/remotes/origin/tr\u{202e}unk";
    let calls: [&[&str]; 5] = [
        &["config", "user.name", "Alice"],
        &["config", "user.email", "alice@example.com"],
        &["commit", "--quiet", "--allow-empty", "-m", "Begin"],
        &["update-ref", hidden, "HEAD"],
        &["symbolic-ref", "refs/remotes/origin/HEAD", hidden],
    ];
    for call in calls {
        git(&desk.project(), call);
    }
    let unshown = text(&desk.init(&["--check", "lines=wc -l README.md"]).stderr);
    let advice = "the first branch of origin has a name that cannot be shown as it is";
    assert!(unshown.contains(advice), "{unshown}");
    let unsaid = desk.init(&["--yes", "--json"]);
    assert_eq!(status(&unsaid), 1);
    assert_eq!(json(&unsaid)["error"]["code"], "no_check");
    assert!(!settings.exists());

    let id = "check:a=b:npm:test";
    let taken = desk.init(&["--take", id, "--yes", "--json"]);
    assert_eq!(status(&taken), 2);
    let why = json(&taken)["error"]["message"].clone();
    assert!(why.as_str().unwrap().contains("yarn run test"), "{why}");

    let set = format!("{id}=cd a=b && yarn run test");
    let own = "--check=lines=wc -l README.md";
    let made = desk.init(&["--set", &set, own, "--yes", "--json"]);
    assert_eq!(status(&made), 0, "{}", text(&made.stderr));
    let made = json(&made);
    assert_eq!(made["base"], Value::Null);
    assert_eq!(
        each(&made["changes"], "command"),
        ["cd a=b && yarn run test", "wc -l README.md"]
    );
}

#[test]
fn what_cannot_be_followed_is_refused_before_anything_is_written() {
    let desk = Desk::repository(&[WEB]);
    let id = "check:web:npm:test";
    let code = |arguments: &[&str]| {
        let refused = desk.init(&[arguments, &["--yes", "--json"]].concat());
        assert_ne!(status(&refused), 0);
        json(&refused)["error"]["code"].as_str().unwrap().to_owned()
    };
    for (arguments, expected) in [
        (["--take", "check:web:npm:tset"], "unknown_proposal"),
        (["--set", "check:web:npm:tset=true"], "unknown_proposal"),
        (["--check", "true"], "no_pair"),
        (["--check", "web-test=true"], "name_taken"),
        (["--check", "own="], "unfit_command"),
    ] {
        assert_eq!(code(&arguments), expected, "{arguments:?}");
    }
    assert_eq!(code(&["--take", id, "--leave", id]), "named_twice");
    let kept = desk.project().join(".git/yw");
    assert!(!kept.exists());
    write(&kept, "init.toml", "version = 2\n");
    assert_eq!(code(&[]), "unread_answers");
    assert!(!kept.join("run.toml").exists());

    let desk = Desk::new(&[WEB]);
    let refused = desk.init(&["--yes", "--json"]);
    assert_eq!(json(&refused)["error"]["code"], "not_a_repository");
}

#[test]
fn the_file_that_leads_everybody_to_the_project_is_written_once_and_without_a_check_too() {
    let desk = Desk::repository(&[]);
    let file = desk.project().join(".yw.toml");
    let server = "https://yw.example.com";
    let of = |project: &str| {
        let named = [
            "--server",
            server,
            "--project",
            project,
            "--repo",
            "widgets",
        ];
        desk.init(&[&named[..], &["--yes", "--json"]].concat())
    };
    let alone = desk.init(&["--project", "acme", "--yes"]);
    assert_eq!(status(&alone), 2);
    assert!(!file.exists());

    let made = of("acme");
    assert_eq!(status(&made), 0, "{}", text(&made.stderr));
    assert!(text(&made.stderr).contains("a run needs a check"));
    let made = json(&made);
    assert_eq!(made["is_written"], false);
    let is_new = |answer: &Value| answer["project_file"]["is_new"].clone();
    assert_eq!(is_new(&made), true);
    let written = fs::read_to_string(&file).unwrap();
    let again = of("acme");
    assert_eq!(status(&again), 0, "{}", text(&again.stderr));
    assert_eq!(is_new(&json(&again)), false);
    assert!(!desk.project().join(".git/yw").exists());

    // Checks come later, and the file that is there stays.
    write(&desk.project(), RUST.0, RUST.1);
    let other = json(&of("globex"));
    assert_eq!(other["is_written"], true);
    assert_eq!(is_new(&other), false);
    assert_eq!(other["project_file"]["project"], "acme");
    assert_eq!(other["project_file"]["repo"], "widgets");
    assert_eq!(fs::read_to_string(&file).unwrap(), written);

    let older = desk.project().join(".dibs.toml");
    fs::rename(&file, &older).unwrap();
    assert_eq!(is_new(&json(&of("globex"))), false);
    assert!(!file.exists());
}

#[test]
fn a_file_that_cannot_lead_to_the_project_is_told_with_what_was_written_all_the_same() {
    let desk = Desk::repository(&[RUST]);
    let named = ["--server", "https://yw.example.com", "--project", "acme"];
    let made = || desk.init(&[&named[..], &["--yes", "--json"]].concat());
    let link = desk.project().join(".yw.toml");
    symlink("nowhere", &link).unwrap();
    let refused = made();
    assert_eq!(status(&refused), 2);
    let code = json(&refused)["error"]["code"].clone();
    assert_eq!(code, "project_file_in_the_way");
    let settings = desk.project().join(".git/yw/run.toml");
    assert!(!settings.exists());

    fs::remove_file(&link).unwrap();
    let may = |mode| fs::set_permissions(desk.project(), Permissions::from_mode(mode)).unwrap();
    may(0o500);
    let halfway = made();
    may(0o700);
    assert_eq!(status(&halfway), 2);
    let why = json(&halfway)["error"]["message"].clone();
    let why = why.as_str().unwrap();
    assert!(why.contains("is written all the same"), "{why}");
    assert!(settings.exists());
}

#[test]
fn a_work_tree_of_a_bare_repository_takes_the_file_for_everybody_and_no_run_settings() {
    let desk = Desk::new(&[]);
    let (bare, tree) = (desk.at("home/widgets.git"), desk.project());
    fs::create_dir(&bare).unwrap();
    git(&bare, &["init", "--quiet", "--bare"]);
    let person = [
        "-c",
        "user.name=Alice",
        "-c",
        "user.email=alice@example.com",
    ];
    let empty = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";
    git(&bare, &["hash-object", "-w", "-t", "tree", "/dev/null"]);
    let begin = ["commit-tree", empty, "-m", "Begin"];
    let commit = git(&bare, &[&person[..], &begin].concat());
    let tree_named = tree.to_str().unwrap();
    git(
        &bare,
        &[
            "worktree",
            "add",
            "--quiet",
            "--detach",
            tree_named,
            commit.trim(),
        ],
    );
    write(&tree, RUST.0, RUST.1);

    let refused = desk.init(&["--yes", "--json"]);
    assert_eq!(status(&refused), 1);
    assert_eq!(json(&refused)["error"]["code"], "no_main_work_tree");
    let named = ["--server", "https://yw.example.com", "--project", "acme"];
    let made = desk.init(&[&named[..], &["--yes", "--json"]].concat());
    assert_eq!(status(&made), 0, "{}", text(&made.stderr));
    assert!(text(&made.stderr).contains("this one has none"));
    assert_eq!(json(&made)["is_written"], false);
    assert!(tree.join(".yw.toml").exists());
    assert!(!bare.join("yw").exists());
}

#[test]
fn the_checks_have_the_time_of_one_run_together() {
    let desk = Desk::repository(&[]);
    let settings = "[run]\ntime = \"1s\"\n\
        [[run.checks]]\nname = \"slow\"\ncommand = \"sleep 60\"\n\
        [[run.checks]]\nname = \"next\"\ncommand = \"touch next\"\n";
    write(&desk.project(), ".git/yw/run.toml", settings);
    let run = desk.init(&["--run-checks", "--yes", "--json"]);
    assert_eq!(status(&run), 1);
    assert_eq!(
        each(&json(&run)["checks"], "came"),
        ["out_of_time", "not_begun"]
    );
    assert!(!text(&run.stderr).contains("next runs"));
    assert!(!desk.project().join("next").exists());
}

#[test]
fn the_checks_run_in_the_folder_one_after_another_once_the_person_agrees() {
    let desk = Desk::repository(&[]);
    let checks = |checks: &[(&str, &str)]| {
        let rows = checks.iter().map(|(name, command)| {
            format!("[[run.checks]]\nname = \"{name}\"\ncommand = \"{command}\"\n")
        });
        let prepare = "[[run.prepare]]\nname = \"install\"\ncommand = \"touch prepared\"\n";
        let text = prepare.to_owned() + &rows.collect::<String>();
        write(&desk.project(), ".git/yw/run.toml", &text);
    };
    let trace = desk.project().join("trace");
    checks(&[
        ("first", "echo first >> trace"),
        ("second", "test -n $YW_RUN && echo second >> trace"),
    ]);
    let unasked = desk.init(&["--run-checks"]);
    assert_eq!(status(&unasked), 2);
    assert!(!trace.exists());

    let passed = desk.init(&["--run-checks", "--yes"]);
    assert_eq!(status(&passed), 0, "{}", text(&passed.stderr));
    assert_eq!(fs::read_to_string(&trace).unwrap(), "first\nsecond\n");
    assert!(!desk.project().join("prepared").exists());

    checks(&[
        ("broken", "echo 3 of 40 do not hold; exit 1"),
        ("away", "exit 75"),
        ("last", "true"),
    ]);
    let settings = desk.project().join(".git/yw/run.toml");
    let by_extension = "[[run.checks]]\nname = \"licences\"\nextension = \"yw.headers\"\n\
        [[run.executors]]\nname = \"php\"\nextension = \"example.places\"\n\
        [[run.checks]]\nname = \"there\"\ncommand = \"true\"\non = \"php\"\n";
    let text_now = fs::read_to_string(&settings).unwrap();
    fs::write(&settings, text_now + by_extension).unwrap();
    let run = desk.init(&["--run-checks", "--yes", "--json"]);
    assert_eq!(status(&run), 1);
    let tried = json(&run);
    assert_eq!(
        each(&tried["checks"], "came"),
        ["failed", "no_verdict", "passed"]
    );
    let skipped = serde_json::json!([
        { "name": "licences", "extension": "yw.headers" },
        { "name": "there", "executor": "php" },
    ]);
    assert_eq!(tried["skipped"], skipped);
    let broken = &tried["checks"][0];
    assert_eq!(broken["ending"], "3 of 40 do not hold");
    let printed = Path::new(broken["printed"].as_str().unwrap());
    assert_eq!(
        fs::read_to_string(printed).unwrap(),
        "3 of 40 do not hold\n"
    );
    // The folder with it stays for the person, who is this test.
    fs::remove_dir_all(printed.ancestors().nth(2).unwrap()).unwrap();
}
