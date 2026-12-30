//! Where a run was cut off that gives its pull request another base, and what it does about it once it
//! goes on.

use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;

use yw_client::private_file::Principal;
use yw_domain::radar::BranchName;
use yw_run::PublicationPhase;
use yw_run_local::RunSettings;

use super::*;
use crate::commands::run::journal::record::{CiOutcome, Destination, NewBase};
use crate::commands::run::sample::{published, with_settings};

/// GitHub with one pull request into the branch that the file `base` names. The files beside the program
/// say what else it does.
const GH: &str = r#"#!/bin/sh
here=$(dirname "$0")
[ ! -f "$here/silent" ] || exit 1
if [ "$3" = PATCH ]; then
  echo >> "$here/changes"
  if [ -f "$here/refuses" ]; then printf 'HTTP/2.0 422 Unprocessable\r\n\r\n{}'; exit 1; fi
  echo release/2 > "$here/base"
fi
state=open; merged=null
[ ! -f "$here/merged" ] || { state=closed; merged='"2026-01-02T03:04:05Z"'; }
printf 'HTTP/2.0 200 OK\r\n\r\n{"number":7,"state":"%s","merged_at":%s,"base":{"ref":"%s","repo":{"full_name":"acme/widgets"}},"head":{"ref":"alice/1-work","sha":"cccccccccccccccccccccccccccccccccccccccc","repo":{"full_name":"acme/widgets"}}}' "$state" "$merged" "$(cat "$here/base")"
"#;

fn github(dir: &Path, base: &str, more: Option<&str>) -> GhForge {
    let program = dir.join("gh");
    fs::write(&program, GH).unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();
    fs::write(dir.join("base"), base).unwrap();
    if let Some(file) = more {
        fs::write(dir.join(file), "").unwrap();
    }
    GhForge::new(&program, dir)
}

fn commit(digit: &str) -> CommitSha {
    CommitSha::parse(&digit.repeat(40)).unwrap()
}

/// A run whose work with `release/2` in it is pushed to the pull request, which goes into `main` for all
/// that it wrote down. The forge had the new base already where it `is_there`.
fn pushed(is_there: bool) -> Record {
    let mut record = with_settings(
        published(CiOutcome::Accepted, false),
        "[run]\nbase = 'main'",
    );
    record.destination = Some(Destination::new("acme/widgets", "main"));
    record.standing = record.publication.clone();
    let attempt = record.publication.as_mut().unwrap();
    attempt.phase = PublicationPhase::Push;
    attempt.target.head = commit("c");
    attempt.target.base = BranchName::parse("release/2").unwrap();
    record.new_base = Some(NewBase {
        base: "release/2".to_owned(),
        branch: BranchName::parse("release/2").unwrap(),
        is_there,
        began: commit("b"),
        counted_from: commit("a"),
    });
    record
}

/// Every place that says where the pull request goes, which are to say one thing.
fn goes_into(record: &Record) -> (Vec<&str>, bool) {
    let policy = record.policy.as_ref().unwrap();
    let RunSettings { base, .. } = &policy.settings;
    let published = record.publication.as_ref().unwrap();
    let destination = record.destination.as_ref().unwrap();
    let all = vec![
        base.as_str(),
        destination.base.as_str(),
        published.target.base.as_str(),
    ];
    (all, policy.base_chosen)
}

#[test]
fn a_run_that_goes_on_after_its_push_has_the_base_changed_once_and_then_says_what_the_forge_says() {
    let (old, new) = ("main", "release/2");
    let third = "release/3";
    for (fell, on_the_forge, more, is_there, changes, now) in [
        ("before the change", old, None, false, 1, new),
        ("after the change", new, None, false, 0, new),
        ("where others had changed it", new, None, true, 0, new),
        ("where others put it back", old, None, true, 0, old),
        (
            "where others gave it a third one",
            third,
            None,
            false,
            0,
            old,
        ),
        (
            "where the forge refuses it",
            old,
            Some("refuses"),
            false,
            1,
            old,
        ),
        ("where it was merged", old, Some("merged"), false, 0, old),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let forge = github(dir.path(), on_the_forge, more);
        let mut record = pushed(is_there);
        let run = record.progress.run.key().clone();
        let journal = Journal::of(dir.path(), &run, Principal::from_env(&|_| None));
        let clock = PublicationClock::start(&record);
        let pull = PrRef::parse("acme/widgets#7").unwrap();
        gets_its_base(&journal, &mut record, &forge, pull, &clock).unwrap();

        let asked = fs::read_to_string(dir.path().join("changes")).unwrap_or_default();
        assert_eq!(asked.lines().count(), changes, "{fell}");
        assert_eq!(goes_into(&record), (vec![now; 3], now == new), "{fell}");
        let attempt = record.publication.as_ref().unwrap();
        assert!(attempt.published_in().is_some(), "{fell}");
        assert_eq!(attempt.target.head, commit("c"), "{fell}: it is pushed");
        let told = record.told_drift().target;
        let told = told.as_ref().map(BranchName::as_str);
        assert_eq!(told, (on_the_forge == third).then_some(third), "{fell}");
        assert_eq!((record.new_base, record.pending), (None, None), "{fell}");
    }
}

#[test]
fn a_run_whose_forge_says_nothing_still_has_the_base_ahead_of_it() {
    let dir = tempfile::tempdir().unwrap();
    let forge = github(dir.path(), "main", Some("silent"));
    let mut record = pushed(false);
    let (run, before) = (record.progress.run.key().clone(), record.clone());
    let journal = Journal::of(dir.path(), &run, Principal::from_env(&|_| None));
    let clock = PublicationClock::start(&record);
    let pull = PrRef::parse("acme/widgets#7").unwrap();
    gets_its_base(&journal, &mut record, &forge, pull, &clock).unwrap();
    assert!(record.pending.is_some());
    assert_eq!(record.new_base, before.new_base);
    assert_eq!(record.publication, before.publication);
    assert_eq!(record.destination, before.destination);
}
