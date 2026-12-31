//! Runs whose work is judged by a program that is plugged in.

use serde_json::{Value, json};
use yw_extension_host::UNKNOWN_CALL;
use yw_run::{JudgedBy, Limit};

use super::*;
use crate::extensions::{licences, plugged_in};
use crate::programs::write_program;

/// Keeps what it is asked, and finds the tree there. `says` answers that call.
const ASKED: &str = r#"read -r asked; echo "$asked" >> asked
id=${asked#*'"id":"'}; id=${id%%'"'*}
tree=${asked#*'"tree":"'}; tree=${tree%%'"'*}
says() { printf '{"jsonrpc":"2.0","id":"%s","result":%s}\n' "$id" "$1"; }
passes() { says '{"outcome":"passed","covered":"refund.rs"}'; }
"#;

/// A factory whose only check is made by a program that does what the `script` says, and the folder of
/// that program.
fn judged_by(implementer: &str, rounds: u32, script: &str) -> (Factory, PathBuf) {
    let mut factory = Factory::new(implementer, APPROVE, rounds);
    let folder = factory.bench.dir.path().join("plugged");
    let more = "variables = [\"LICENCES_TOKEN\"]\n[settings]\nallow = { type = \"texts\" }\n";
    let manifest = plugged_in(&folder, more, &format!("{ASKED}{script}"));
    let settings = licences(
        "example.licences",
        "allow = [\"MIT\"]",
        &[&manifest],
        "\"LICENCES_TOKEN\"",
    );
    factory.settings.checks = settings.checks;
    factory.settings.extensions = settings.extensions;
    factory.terminal = vec![("LICENCES_TOKEN", "t-1")];
    (factory, folder)
}

/// What the program in the `folder` was asked, call by call.
fn asked(folder: &Path) -> Vec<Value> {
    let asked = fs::read_to_string(folder.join("asked")).unwrap_or_default();
    let asked = asked.lines().map(serde_json::from_str);
    asked.collect::<Result<_, _>>().unwrap()
}

#[test]
fn what_a_program_finds_goes_back_to_the_agent_and_work_that_it_passes_is_published() {
    let judges = r#"if grep -q skip_zero "$tree/refund.rs"; then passes; exit; fi
says '{"outcome":"violated","covered":"refund.rs","findings":[
{"file":"refund.rs","line":1,"rule":"no-zero","text":"Zero\n is charged."},
{"file":"refund.rs","rule":"tested","text":"It has no test."}]}'"#;
    let (factory, _) = judged_by(WRONG_THEN_RIGHT, 1, judges);
    let progress = factory.work();
    assert_eq!(*progress.run.state(), published());
    assert_eq!(progress.run.fixes(), 1);

    let first = factory.implementer.prompt(1);
    assert!(first.contains("yw makes them itself: licences."), "{first}");
    assert!(first.contains("\n- `cargo fmt`\n\n"), "{first}");
    let fix = factory.implementer.prompt(2);
    let told = "refund.rs:1: Zero is charged. (no-zero)\nrefund.rs: It has no test. (tested)\n";
    assert!(fix.contains(told), "{fix}");

    let checks = progress.run.checks().unwrap().all();
    let by = JudgedBy {
        extension: "example.licences".to_owned(),
        version: "1.4.0".to_owned(),
        protocol: 1,
        covered: "refund.rs".to_owned(),
    };
    let [check] = checks else {
        panic!("{checks:?}")
    };
    assert_eq!((&*check.name, check.by.as_ref()), ("licences", Some(&by)));
}

#[test]
fn a_program_that_does_not_judge_holds_the_run_and_only_its_own_failure_is_tried_again() {
    let broken = r#"says '{"outcome":"broken","reason":"hidden-4711"}'"#;
    for (script, calls, told) in [
        (
            r#"says '{"outcome":"incomplete","reason":"No lock file."}'"#,
            1,
            "had too little to judge the work by: No lock file.",
        ),
        (
            r#"says '{"outcome":"asks","question":"Is\u001b[31m 0BSD\nallowed?"}'"#,
            1,
            "asks a person to decide first: Is",
        ),
        (broken, 3, "it failed itself"),
        (
            "echo hidden-4711 | tee /dev/stderr; exit 3",
            3,
            "What it printed is in",
        ),
    ] {
        let (factory, folder) = judged_by(RIGHT, 1, script);
        let progress = factory.work();
        assert_eq!(*progress.run.state(), State::Checking, "{script}");
        let why = progress.run.held_up().unwrap();
        assert!(why.contains("'licences'") && why.contains(told), "{why}");
        assert!(!why.contains("hidden-4711"), "{why}");
        assert!(!why.contains(char::is_control), "{why}");
        assert_eq!(asked(&folder).len(), calls, "{script}");
        assert_eq!((progress.run.fixes(), factory.implementer.calls()), (0, 1));
    }
}

#[test]
fn a_program_is_told_which_work_it_judges_and_gets_only_the_variables_given_to_it() {
    let (mut factory, folder) = judged_by(RIGHT, 0, "env > env; passes");
    factory.settings.variables = vec!["REGION".to_owned()];
    factory.terminal.push(("REGION", "north"));
    let progress = factory.work();
    assert_eq!(*progress.run.state(), published());

    let asked = asked(&folder);
    let [asked] = asked.as_slice() else {
        panic!("{asked:?}")
    };
    let told = &asked["params"];
    assert_eq!(told["check"], json!("licences"));
    assert_eq!(told["tree"], json!(factory.tree()));
    assert_eq!(
        told["commit"],
        json!(progress.run.checked_head().unwrap().as_str())
    );
    assert_eq!(told["settings"], json!({ "allow": ["MIT"] }));
    let context =
        json!({ "project": "acme/widgets", "run": "r-1", "step": "checks", "attempt": "1" });
    assert_eq!(told["context"], context);

    let has = read(&folder.join("env"));
    let has = |line: &str| has.lines().any(|one| one.starts_with(line));
    assert!(has("LICENCES_TOKEN=t-1") && has("YW_RUN=r-1"));
    // Cargo sets the second for every test it runs, so it is there to leak.
    assert!(!has("REGION=") && !has("CARGO_MANIFEST_DIR="));
}

/// Work with a file in a folder and one that can be run, and with what is no file of the work: one that git
/// ignores, a link, and a repository within the repository.
const MANY_FILES: &str = r#"*) echo 'fn refund() { skip_zero() }' > refund.rs
mkdir -p 'src/a b' build vendor/tools
echo 'fn price() {}' > 'src/a b/ціна.rs'
echo 'exit 0' > run.sh; chmod +x run.sh; ln -s refund.rs link.rs
echo build/ > .gitignore; echo 'fn made() {}' > build/made.rs
git update-index --add --cacheinfo "160000,$(git rev-parse HEAD),vendor/tools"
git add --all; git commit --quiet --message 'Skip refunds of zero'
echo 'Skipped refunds of zero.' ;;"#;

#[test]
fn a_program_is_told_the_files_of_the_work_anew_each_time_whatever_it_did_to_the_list() {
    let script = r#"files=${asked#*'"files":"'}; files=${files%%'"'*}
call=$(grep -c . asked)
cat "$files" > "named-$call"; ls -A "${files%/*}" >> beside; echo mine > "$files"
if [ "$call" = 1 ]; then says '{"outcome":"broken","reason":"Not yet."}'; else passes; fi"#;
    let (factory, folder) = judged_by(MANY_FILES, 0, script);
    let progress = factory.work();
    assert_eq!(*progress.run.state(), published(), "{progress:?}");

    let files = ".gitignore\0refund.rs\0run.sh\0src/a b/ціна.rs\0";
    assert_eq!(read(&folder.join("named-1")), files);
    assert_eq!(read(&folder.join("named-2")), files);
    // Whoever is let into the folder of the list sees nothing else of the run.
    assert_eq!(read(&folder.join("beside")).lines().count(), 2);
    for asked in asked(&folder) {
        let list = Path::new(asked["params"]["files"].as_str().unwrap()).to_owned();
        assert!(!list.parent().unwrap().exists(), "{list:?}");
    }
}

#[test]
fn a_program_that_is_another_one_or_unusable_by_the_time_of_the_check_is_not_asked() {
    let changed = format!("#!/bin/sh\n{ASKED}passes # as it likes\n");
    for (file, text) in [("judge", changed.as_str()), ("extension.toml", "")] {
        let (factory, folder) = judged_by(RIGHT, 0, "passes");
        let progress = factory.work_with(|progress| {
            if *progress.run.state() == State::Checking {
                fs::write(folder.join(file), text).unwrap();
            }
        });
        assert_eq!(*progress.run.state(), State::Checking);
        let why = progress.run.held_up().unwrap();
        for told in [
            "'example.licences' is not the one any more",
            "version 1.4.0",
        ] {
            assert!(why.contains(told), "{why}");
        }
        assert_eq!(asked(&folder), Vec::<Value>::new());
    }
}

#[test]
fn a_program_that_changes_the_work_or_outlasts_the_time_of_the_run_ends_it() {
    let (factory, _) = judged_by(RIGHT, 0, "echo '// more' >> \"$tree/refund.rs\"; passes");
    let progress = factory.work();
    let changed = matches!(progress.run.state(), State::Failed(Failure::WorkChanged(_)));
    assert!(changed, "{progress:?}");

    let (mut factory, _) = judged_by(RIGHT, 0, "sleep 60; passes");
    factory.settings.limits = Limits::new(time::Duration::seconds(5), 0, None).unwrap();
    let progress = factory.work();
    assert_eq!(
        *progress.run.state(),
        State::Failed(Failure::Limit(Limit::Time))
    );
}

#[test]
fn work_whose_changes_git_is_told_to_overlook_waits_for_a_person_and_is_not_judged() {
    let redirects = "git worktree add -q --detach ../copy && git config extensions.worktreeConfig true && \
                     git config --worktree core.worktree $(cd ../copy && pwd)";
    for (command, told) in [
        (
            "git update-index --assume-unchanged refund.rs",
            "not to look for changes of refund.rs",
        ),
        (redirects, "in another folder"),
    ] {
        let (mut factory, folder) = judged_by(RIGHT, 1, "passes");
        let check = format!("[[run.checks]]\nname = \"tests\"\ncommand = \"{command}\"\n");
        let checks = RunFile::parse(&check).unwrap().settings.checks;
        factory.settings.checks.splice(..0, checks);
        let progress = factory.work();
        assert_eq!(*progress.run.state(), State::Checking, "{progress:?}");
        let why = progress.run.held_up().unwrap();
        assert!(why.contains(told), "{why}");
        assert_eq!(asked(&folder), Vec::<Value>::new());
    }
}

#[test]
fn a_check_of_a_host_that_was_replaced_meanwhile_is_not_taken_for_one_that_failed() {
    let mut factory = Factory::new(RIGHT, APPROVE, 1);
    let program = factory.bench.dir.path().join("host");
    write_program(
        &program,
        &format!("echo x >> \"$0-calls\"; exit {UNKNOWN_CALL}"),
    );
    factory.finder.host.as_mut().unwrap().program = program;
    factory.settings.checks = licences("host.headers", "allow = [\"MIT\"]", &[], "").checks;
    let progress = factory.work();
    assert_eq!(*progress.run.state(), State::Checking);
    let why = progress.run.held_up().unwrap();
    assert!(
        why.contains("yw was updated") && why.contains("resume the run"),
        "{why}"
    );
    let calls = fs::read_to_string(factory.bench.dir.path().join("host-calls")).unwrap();
    assert_eq!(calls, "x\n");
}
