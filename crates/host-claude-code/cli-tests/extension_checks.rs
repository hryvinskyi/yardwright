//! Runs whose work is judged by an extension beside the project's commands: a program or a module that is
//! plugged in, or a check that is built into yw.

use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;

use tempfile::TempDir;
use yw_test_server::TestServer;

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

/// Lets all work pass, and names as what it covered the first 9 bytes of `refund.rs`, which it opens in the
/// first folder that it is given.
const READS_WORK: &str = r#"(module
(import "wasi_snapshot_preview1" "fd_read" (func $read (param i32 i32 i32 i32) (result i32)))
(import "wasi_snapshot_preview1" "fd_write" (func $write (param i32 i32 i32 i32) (result i32)))
(import "wasi_snapshot_preview1" "path_open" (func $open (param i32 i32 i32 i32 i32 i64 i64 i32 i32) (result i32)))
(memory (export "memory") 2)
(data (i32.const 100) "refund.rs")
(data (i32.const 200) "{\"jsonrpc\":\"2.0\",\"id\":\"")
(data (i32.const 300) "\",\"result\":{\"outcome\":\"passed\",\"covered\":\"")
(data (i32.const 400) "\"}}\n")
(func $print (param $at i32) (param $long i32)
  (i32.store (i32.const 0) (local.get $at))
  (i32.store (i32.const 4) (local.get $long))
  (drop (call $write (i32.const 1) (i32.const 0) (i32.const 1) (i32.const 8))))
(func (export "_start") (local $end i32)
  (i32.store (i32.const 0) (i32.const 1000))
  (i32.store (i32.const 4) (i32.const 60000))
  (drop (call $read (i32.const 0) (i32.const 0) (i32.const 1) (i32.const 8)))
  ;; The identifier begins after 23 bytes and ends before the next quotation mark.
  (local.set $end (i32.const 1023))
  (loop $next
    (local.set $end (i32.add (local.get $end) (i32.const 1)))
    (br_if $next (i32.ne (i32.load8_u (local.get $end)) (i32.const 34))))
  (if (call $open (i32.const 3) (i32.const 0) (i32.const 100) (i32.const 9) (i32.const 0)
        (i64.const 2) (i64.const 2) (i32.const 0) (i32.const 12))
    (then (unreachable)))
  (i32.store (i32.const 0) (i32.const 500))
  (i32.store (i32.const 4) (i32.const 9))
  (drop (call $read (i32.load (i32.const 12)) (i32.const 0) (i32.const 1) (i32.const 8)))
  (call $print (i32.const 200) (i32.const 23))
  (call $print (i32.const 1023) (i32.sub (local.get $end) (i32.const 1023)))
  (call $print (i32.const 300) (i32.const 42))
  (call $print (i32.const 500) (i32.const 9))
  (call $print (i32.const 400) (i32.const 4))))"#;

const ENDLESS: &str = r#"(module (memory (export "memory") 1)
(func (export "_start") (loop $again (br $again))))"#;

/// A lab whose work lies on a disk that modules are given. The folder of the system can be on another.
fn lab_for_modules() -> Lab {
    let root = TempDir::new_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    Lab::at(root, TestServer::start().unwrap(), &[PROGRAM], true)
}

/// Has a module with this `text` judge the work of every run.
fn judged_by_module(lab: &Lab, text: &str) {
    let folder = lab.root.path().join("plugged");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("judge.wasm"), wat::parse_str(text).unwrap()).unwrap();
    let manifest = MANIFEST.replace("program = \"judge\"", "module = \"judge.wasm\"");
    fs::write(folder.join("extension.toml"), manifest).unwrap();
    plug_in(lab, &folder.join("extension.toml"));
}

/// The record of the run known by this `key`, and the file it is in.
fn record(lab: &Lab, key: &str) -> (PathBuf, Value) {
    let file = lab.journal(key);
    let record = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    (file, record)
}

/// Has a program that does what the `script` says judge the work of every run, and answers its manifest.
fn judged_by(lab: &Lab, script: &str) -> PathBuf {
    let folder = lab.root.path().join("plugged");
    let manifest = folder.join("extension.toml");
    fs::create_dir(&folder).unwrap();
    let judge = folder.join("judge");
    fs::write(&judge, format!("{ASKED}{script}\n")).unwrap();
    fs::set_permissions(&judge, fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(&manifest, MANIFEST).unwrap();
    plug_in(lab, &manifest);
    manifest
}

/// Has the extension of this `manifest` judge the work of every run.
fn plug_in(lab: &Lab, manifest: &Path) {
    append(
        lab,
        &format!(
            "[[run.extensions]]\nmanifest = '{}'\n\
             [[run.checks]]\nname = 'licences'\nextension = 'example.licences'\n",
            manifest.display()
        ),
    );
}

/// Has the settings name a program for that whose manifest, which this answers, is not there.
pub(super) fn lacks_its_judge(lab: &Lab) -> PathBuf {
    let manifest = judged_by(lab, "passes");
    fs::remove_file(&manifest).unwrap();
    manifest
}

/// How many times the program of the `manifest` was asked.
fn asked(manifest: &Path) -> usize {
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

#[test]
fn a_module_judges_the_work_that_it_reads_and_the_run_keeps_by_whom_it_was_judged() {
    let lab = lab_for_modules();
    judged_by_module(&lab, READS_WORK);
    let item = lab.item(615, "Skip refunds of zero");
    let ran = lab.yw(&["run", &item]);
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    assert_eq!(lab.creates(), 1, "{}", text(&ran.stdout));

    let (_, record) = record(&lab, &Lab::key(&ran));
    let checks = &record["record"]["progress"]["run"]["checks"];
    let checks = checks.as_array().unwrap();
    let by = checks.iter().find(|check| check["name"] == "licences");
    let expected = json!({
        "extension": "example.licences", "version": "1.4.0", "protocol": 1, "covered": "fn refund",
    });
    assert_eq!(by.unwrap()["by"], expected, "{checks:?}");
}

#[test]
fn a_module_that_does_not_end_is_ended_with_the_time_of_the_run() {
    let lab = lab_for_modules();
    judged_by_module(&lab, ENDLESS);
    let settings = lab.api.join(".git/yw/run.toml");
    let limited = fs::read_to_string(&settings).unwrap();
    let limited = limited.replacen("[run]", "[run]\ntime = '5s'", 1);
    fs::write(settings, limited).unwrap();
    let item = lab.item(616, "Skip refunds of zero");
    let ran = lab.yw(&["run", &item]);
    let told = text(&ran.stdout);
    assert!(
        told.contains("its time was up"),
        "{told}{}",
        text(&ran.stderr)
    );
    assert_eq!((lab.calls("implement"), lab.creates()), (1, 0));
}

#[test]
fn a_check_of_yw_itself_judges_without_a_manifest_and_an_updated_yw_does_not_go_on_with_it() {
    let lab = lab(true);
    append(
        &lab,
        "[[run.checks]]\nname = 'licences'\nextension = 'yw.headers'\n\
         settings = { allow = ['MIT'], endings = ['.rs'] }\n",
    );
    let named = "// SPDX-License-Identifier: MIT\nfn refund() { skip_zero(); keep_fee() }\n";
    fs::write(lab.bin.join("writes-2"), named).unwrap();
    write(&lab.bin, "crash-review", "");
    let item = lab.item(617, "Skip refunds of zero");
    let ended = lab.yw(&["run", &item]);
    assert!(!ended.status.success(), "{}", text(&ended.stdout));
    let fix = fs::read_to_string(lab.bin.join("implement-prompt-2")).unwrap();
    assert!(
        fix.contains("refund.rs: The first 10 lines name no licence."),
        "{fix}"
    );

    let key = Lab::key(&ended);
    let (file, begun) = record(&lab, &key);
    let mut other = begun.clone();
    let pin = &mut other["record"]["policy"]["extensions"][0];
    assert_eq!(pin["kind"], "built_in", "{pin}");
    pin["version"] = "0.0.1".into();
    fs::write(&file, serde_json::to_vec(&other).unwrap()).unwrap();
    let refused = lab.yw(&["run", "resume", &key]);
    let why = text(&refused.stderr);
    assert!(!refused.status.success(), "{}", text(&refused.stdout));
    assert!(why.contains("yw was updated since run"), "{why}");
    assert!(why.contains("not the version 0.0.1 any more"), "{why}");

    fs::write(&file, serde_json::to_vec(&begun).unwrap()).unwrap();
    let resumed = lab.yw(&["run", "resume", &key]);
    assert!(resumed.status.success(), "{}", text(&resumed.stderr));
    assert_eq!(lab.creates(), 1, "{}", text(&resumed.stdout));
}
