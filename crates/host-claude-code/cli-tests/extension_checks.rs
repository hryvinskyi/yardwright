//! Runs whose work is judged by a program that is plugged in beside the project's commands.

use std::os::unix::fs::PermissionsExt as _;

use super::checks::append;
use super::pipelines::answered::researching;
use super::*;

/// Keeps what it is asked in the file `asked`. `says` answers that call, and `passes` finds nothing wrong.
const ASKED: &str = r#"#!/bin/sh
read -r asked; echo "$asked" >> asked
id=${asked#*'"id":"'}; id=${id%%'"'*}
tree=${asked#*'"tree":"'}; tree=${tree%%'"'*}
says() { printf '{"jsonrpc":"2.0","id":"%s","result":%s}\n' "$id" "$1"; }
passes() { says '{"outcome":"passed","covered":"refund.rs"}'; }
"#;

const MANIFEST: &str = "contract = 1\nid = \"example.licences\"\nversion = \"1.4.0\"\nprotocols = [1]\n\
     program = \"judge\"\noperations = [\"check\"]\n";

/// Has a program that does what the `script` says judge the work of every run, and answers its manifest.
fn judged_by(lab: &Lab, script: &str) -> PathBuf {
    let folder = lab.root.path().join("plugged");
    let manifest = folder.join("extension.toml");
    fs::create_dir(&folder).unwrap();
    let judge = folder.join("judge");
    fs::write(&judge, format!("{ASKED}{script}\n")).unwrap();
    fs::set_permissions(&judge, fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(&manifest, MANIFEST).unwrap();
    append(
        lab,
        &format!(
            "[[run.extensions]]\nmanifest = '{}'\n\
             [[run.checks]]\nname = 'licences'\nextension = 'example.licences'\n",
            manifest.display()
        ),
    );
    manifest
}

/// Has the settings name a program for that whose manifest, which this answers, is not there.
pub(super) fn lacks_its_judge(lab: &Lab) -> PathBuf {
    let manifest = judged_by(lab, "passes");
    fs::remove_file(&manifest).unwrap();
    manifest
}

/// How many times the program of the `manifest` was asked.
fn asked(manifest: &std::path::Path) -> usize {
    let asked = fs::read_to_string(manifest.with_file_name("asked")).unwrap_or_default();
    asked.lines().count()
}

#[test]
fn what_a_program_finds_is_put_right_before_the_pull_request_opens_and_another_agent_is_judged_by_it_too()
 {
    let lab = lab(true);
    append(
        &lab,
        "[run.profiles.fast.implementer_profile]\nmodel = 'example-fast'\n",
    );
    let judges = r#"if grep -q keep_fee "$tree/refund.rs"; then passes; exit; fi
says '{"outcome":"violated","covered":"refund.rs","findings":[{"file":"refund.rs","rule":"fee","text":"The fee is lost."}]}'"#;
    let manifest = judged_by(&lab, judges);
    for (call, more) in [(2, ""), (3, "log(); ")] {
        let fixed = format!("fn refund() {{ {more}skip_zero(); keep_fee() }}\n");
        fs::write(lab.bin.join(format!("writes-{call}")), fixed).unwrap();
    }
    let item = lab.item(610, "Skip refunds of zero");
    let ran = lab.yw(&["run", &item]);
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    let fix = fs::read_to_string(lab.bin.join("implement-prompt-2")).unwrap();
    assert!(fix.contains("refund.rs: The fee is lost. (fee)"), "{fix}");
    let published = || {
        let work = format!("{}:refund.rs", lab.branch(&item));
        git(&lab.remote(), &["show", &work])
    };
    assert!(published().contains("keep_fee"), "{}", published());
    assert_eq!((asked(&manifest), lab.creates()), (2, 1));

    let key = Lab::key(&ran);
    let words = ["run", "tell", &key, "Log it too.", "--profile", "fast"];
    for command in [&words[..], &["run", "resume", &key]] {
        let done = lab.yw(command);
        assert!(done.status.success(), "{}", text(&done.stderr));
    }
    assert!(published().contains("log()"), "{}", published());
    assert_eq!((asked(&manifest), lab.creates()), (3, 1));
}

#[test]
fn work_that_nobody_could_judge_is_not_begun_and_preflight_and_a_listener_say_the_same_of_it() {
    let lab = lab(true);
    let manifest = lacks_its_judge(&lab);
    let item = lab.item(611, "Skip refunds of zero");
    let told = |args: &[&str]| -> Value {
        let told = lab.yw(&[&["--json"], args].concat());
        serde_json::from_slice(&told.stdout).unwrap()
    };
    let refused = &told(&["run", &item])["error"];
    assert_eq!(refused["code"], "extension_unusable", "{refused}");
    let why = refused["message"].as_str().unwrap();
    assert!(why.contains(manifest.to_str().unwrap()), "{why}");
    assert_eq!(lab.item_json(&item)["claim"], Value::Null);
    assert!(!lab.root.path().join("alice/state/runs").exists());

    let checks = &told(&["run", "preflight"])["checks"];
    assert_eq!(checks["status"], "blocked", "{checks}");
    assert_eq!(checks["why"], why);
    let listens = lab.yw(&["run", "listen"]);
    assert!(!listens.status.success(), "{}", text(&listens.stdout));
    let says = text(&listens.stderr);
    assert!(says.contains(why), "{says}");
}

#[test]
fn a_run_cut_off_while_it_is_judged_is_judged_anew_and_only_by_the_program_it_began_with() {
    let lab = lab(true);
    let cut_off = "if [ ! -f cut ]; then touch cut; kill -9 $PPID; exit 1; fi\npasses";
    let manifest = judged_by(&lab, cut_off);
    let item = lab.item(612, "Skip refunds of zero");
    let ended = lab.yw(&["run", &item]);
    assert!(!ended.status.success(), "{}", text(&ended.stdout));
    let key = Lab::key(&ended);

    let newer = MANIFEST.replace("1.4.0", "1.5.0") + "variables = [\"LICENCES_TOKEN\"]\n";
    for other in [&*newer, "damaged"] {
        fs::write(&manifest, other).unwrap();
        let refused = lab.yw(&["run", "resume", &key]);
        assert!(!refused.status.success(), "{}", text(&refused.stdout));
        let why = text(&refused.stderr);
        for part in ["'example.licences'", "Put its version 1.4.0 back"] {
            assert!(why.contains(part), "{why}");
        }
    }
    assert_eq!(asked(&manifest), 1);

    fs::write(&manifest, MANIFEST).unwrap();
    let resumed = lab.yw(&["run", "resume", &key]);
    assert!(resumed.status.success(), "{}", text(&resumed.stderr));
    let done = (asked(&manifest), lab.calls("implement"), lab.creates());
    assert_eq!(done, (2, 1, 1), "{}", text(&resumed.stdout));
}

#[test]
fn work_is_not_published_once_the_program_that_judged_it_is_another_one() {
    let lab = lab(true);
    let manifest = judged_by(&lab, "passes");
    append(
        &lab,
        &format!(
            "[[run.before_push]]\nname = 'update'\ncommand = \"echo 'arguments = 1' >> '{}'\"\n",
            manifest.display()
        ),
    );
    let item = lab.item(613, "Skip refunds of zero");
    let ran = lab.yw(&["run", &item]);
    let told = text(&ran.stdout);
    let why = "the extension 'example.licences' changed after it judged the work";
    assert!(told.contains(why), "{told}{}", text(&ran.stderr));
    assert_eq!((asked(&manifest), lab.creates()), (1, 0));
    let shown = git(&lab.remote(), &["branch", "--list", &lab.branch(&item)]);
    assert_eq!(shown, "");
}

#[test]
fn a_run_that_only_answers_needs_no_program_that_judges_work() {
    let lab = researching();
    lacks_its_judge(&lab);
    let item = lab.item(614, "Why is the bill a cent off?");
    let ran = lab.yw(&["run", &item, "--pipeline", "research"]);
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    let told = text(&ran.stdout);
    assert!(told.contains("answered in a note on its item"), "{told}");
}
