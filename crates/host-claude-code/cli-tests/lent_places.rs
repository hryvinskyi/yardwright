//! Runs whose commands run in a place that a program lends them, and what becomes of that place.

use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;

use super::checks::append;
use super::clean_up::log;
use super::diagnostics::{prepared_slot, settings};
use super::pipelines::answered::researching;
use super::pipelines::{QUICK, describe};
use super::*;

/// Lends the folder `place` beside itself, which has a copy of the work, and keeps in `asked` what it was
/// asked to do. While there is a file `stays` it does not take the place back.
const LENDS: &str = r#"#!/bin/sh
here=$(dirname "$0"); request=$(cat)
of() { printf %s "$request" | sed "s/.*\"$1\":\"\([^\"]*\)\".*/\1/"; }
says() { printf '{"jsonrpc":"2.0","id":"%s","result":%s}\n' "$(of id)" "$1"; exit; }
of method >> "$here/asked"; echo >> "$here/asked"
case $(of method) in
provide) mkdir -p "$here/place"; cp "$(of tree)/"* "$here/place"
  says '{"outcome":"ready","handle":"place-1","offers":{"tools":{"php":"8.3.12"}}}';;
execute) cd "$here/place" || exit 1; sh -c "$(of command)" >&2; says "{\"outcome\":\"ended\",\"status\":$?}";;
release) [ -e "$here/stays" ] && says '{"outcome":"kept","reason":"the host is busy"}'
  rm -rf "$here/place"; says '{"outcome":"released"}';;
esac
"#;

const MANIFEST: &str = "contract = 1\nid = \"example.places\"\nversion = \"1.0.0\"\nprotocols = [1]\n\
     program = \"lend\"\noperations = [\"provide\", \"execute\", \"release\"]\n";

/// A program of its own folder that lends a place. Answers the folder.
pub(super) fn lender(lab: &Lab) -> PathBuf {
    let folder = lab.root.path().join("lender");
    fs::create_dir(&folder).unwrap();
    let program = folder.join("lend");
    fs::write(&program, LENDS).unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(folder.join("extension.toml"), MANIFEST).unwrap();
    folder
}

/// Has commands prepare and check the work of every run in a place whose PHP is to be of this `version`.
/// Answers the folder of the program that lends it.
fn lent(lab: &Lab, version: &str) -> PathBuf {
    let folder = lender(lab);
    let manifest = folder.join("extension.toml");
    let manifest = manifest.display();
    append(
        lab,
        &format!(
            "[[run.extensions]]\nmanifest = '{manifest}'\n\
             [[run.executors]]\nname = 'php'\nextension = 'example.places'\n\
             needs = {{ tools = {{ php = '{version}' }} }}\n\
             [[run.prepare]]\nname = 'install'\ncommand = 'touch installed'\non = 'php'\n\
             [[run.checks]]\nname = 'suite'\n\
             command = 'test -f installed && grep -q skip_zero refund.rs'\non = 'php'\n"
        ),
    );
    folder
}

pub(super) fn asked(lender: &Path) -> Vec<String> {
    let asked = fs::read_to_string(lender.join("asked")).unwrap_or_default();
    asked.split_whitespace().map(str::to_owned).collect()
}

#[test]
fn work_is_prepared_and_checked_in_the_place_that_is_lent_and_that_is_given_up_with_the_tree() {
    let lab = lab(true);
    let lender = lent(&lab, "8.3");
    let preflight = text(&lab.yw(&["run", "preflight"]).stdout);
    assert!(
        preflight.contains("executor php runs install, suite"),
        "{preflight}"
    );
    assert!(asked(&lender).is_empty());
    let ran = lab.yw(&["run", &lab.item(810, "Skip refunds of zero")]);
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    assert_eq!(lab.creates(), 1);
    let asked = asked(&lender);
    let first: Vec<&str> = asked.iter().take(4).map(String::as_str).collect();
    assert_eq!(first, ["provide", "execute", "provide", "execute"]);
    assert_eq!(asked.last().unwrap(), "release");
    assert!(!lender.join("place").exists());
}

/// Only the place has the file that the command looks for.
#[test]
fn a_step_of_a_pipeline_has_its_own_command_run_in_the_place() {
    let lab = lab(true);
    let lender = lent(&lab, "8.3");
    let style = |on: &str| {
        let run = format!("[{{ name = 'style', command = 'test -f installed', on = '{on}' }}]");
        QUICK.replace("contract = 1", "contract = 2")
            + &format!("[[steps]]\nname = 'style'\ndoes = 'checks'\nrun = {run}\n")
    };
    describe(&lab, "quick", &style("ruby"));
    let item = lab.item(813, "Skip refunds of zero");
    let refused = lab.yw(&["run", &item, "--pipeline", "quick"]);
    let why = text(&refused.stderr);
    assert!(why.contains("'style' runs on 'ruby'"), "{why}");
    assert!(asked(&lender).is_empty());

    describe(&lab, "quick", &style("php"));
    let ran = lab.yw(&["run", &item, "--pipeline", "quick"]);
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    assert_eq!(lab.creates(), 1);
    let prompt = fs::read_to_string(lab.bin.join("implement-prompt-1")).unwrap();
    assert!(
        prompt.contains("yw makes them itself: suite, style."),
        "{prompt}"
    );
}

#[test]
fn a_place_that_is_not_given_up_is_told_of_and_keeps_the_work_from_nobody() {
    let lab = lab(true);
    let lender = lent(&lab, "8.3");
    fs::write(lender.join("stays"), "").unwrap();
    let ran = lab.yw(&["run", &lab.item(811, "Skip refunds of zero")]);
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    assert_eq!(lab.creates(), 1);
    let said = text(&ran.stderr);
    for part in ["the executor 'php' is not given up", "the host is busy"] {
        assert!(said.contains(part), "{said}");
    }
    let key = Lab::key(&ran);
    let stands = || {
        let listed = lab.yw(&["run", "status"]);
        text(&listed.stdout).contains(&format!("still stands. yw run resume {key}"))
    };
    assert!(stands());
    lab.yw(&["run", "resume", &key]);
    assert!(stands(), "the host is busy still");
    fs::remove_file(lender.join("stays")).unwrap();
    lab.yw(&["run", "resume", &key]);
    assert!(!stands() && !lender.join("place").exists());
}

#[test]
fn a_run_whose_place_lacks_what_it_needs_waits_for_its_person_and_no_command_runs() {
    let lab = lab(true);
    let lender = lent(&lab, "8.4");
    let ran = lab.yw(&["run", &lab.item(812, "Skip refunds of zero")]);
    let (said, key) = (text(&ran.stdout) + &text(&ran.stderr), Lab::key(&ran));
    assert!(said.contains("8.4") && said.contains("8.3.12"), "{said}");
    assert_eq!((lab.calls("implement"), lab.creates()), (0, 0));
    assert!(!asked(&lender).contains(&"execute".to_owned()));
    lab.yw(&["run", "stop", &key]);
    assert!(!lender.join("place").exists());
}

/// Nothing judges the work of such a run, and its tree is prepared as that of any other.
#[test]
fn a_run_that_only_answers_is_prepared_in_the_place_too() {
    let lab = researching();
    let lender = lent(&lab, "8.3");
    let item = lab.item(814, "Skip refunds of zero");
    let ran = lab.yw(&["run", &item, "--pipeline", "research"]);
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    assert_eq!(asked(&lender), ["provide", "execute", "release"]);
}

/// What became of a program since that does something else is not in the way of the one that lends.
#[test]
fn a_place_of_a_tree_that_went_back_to_the_pool_is_told_of_and_given_up_whatever_else_is_broken() {
    let lab = lab(true);
    settings(&lab, "worktree = 'pool'");
    prepared_slot(&lab);
    let lender = lent(&lab, "8.3");
    let other = lab.root.path().join("other.toml");
    let manifest = MANIFEST.replace("example.places", "example.other");
    fs::write(&other, manifest.replace("\"lend\"", "\"lender/lend\"")).unwrap();
    let source = format!("[[run.extensions]]\nmanifest = '{}'\n", other.display());
    append(&lab, &source);
    fs::write(lender.join("stays"), "").unwrap();
    let ran = lab.yw(&["run", &lab.item(815, "Skip refunds of zero")]);
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    let key = Lab::key(&ran);
    assert_eq!(lab.server.requests_to("/v1/worktrees/release"), 1);
    let listed = text(&lab.yw(&["run", "status"]).stdout);
    assert!(listed.contains("still stands. yw run resume"), "{listed}");

    fs::remove_file(other).unwrap();
    fs::remove_file(lender.join("stays")).unwrap();
    lab.yw(&["run", "resume", &key]);
    assert!(!lender.join("place").exists());
}

#[test]
fn a_command_that_cannot_clean_up_in_the_place_is_told_of_with_the_place() {
    let lab = lab(true);
    let lender = lent(&lab, "8.3");
    let cleans = "[[run.clean_up]]\nname = 'stack'\ncommand = 'true'\non = 'php'\n";
    append(&lab, cleans);
    let gone = lender.join("extension.toml");
    let removes = format!("rm '{}'; exit 1", gone.display());
    append(
        &lab,
        &format!("[[run.prepare]]\nname = 'fill'\ncommand = \"{removes}\"\n"),
    );
    let key = Lab::key(&lab.yw(&["run", &lab.item(816, "Skip refunds of zero")]));
    let log = log(&lab, &key);
    for told in [
        "the clean-up command 'stack' could not be run",
        "of the executor 'php' is not given up",
    ] {
        assert!(log.contains(told), "{log}");
    }
}

/// The run itself began when the settings knew no place.
#[test]
fn a_place_for_a_tree_that_a_person_opened_is_given_up_by_the_settings_of_that_day() {
    let lab = lab(true);
    let ran = lab.yw(&["run", &lab.item(817, "Skip refunds of zero")]);
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    let key = Lab::key(&ran);
    let lender = lent(&lab, "8.3");
    let opened = lab.yw(&["run", "tree", &key]);
    assert!(opened.status.success(), "{}", text(&opened.stderr));
    fs::write(lender.join("stays"), "").unwrap();
    lab.yw(&["run", "tree", &key, "--close"]);
    assert!(lender.join("place").exists());
    fs::remove_file(lender.join("stays")).unwrap();
    lab.yw(&["run", "resume", &key]);
    assert!(!lender.join("place").exists());
}
