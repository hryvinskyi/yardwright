use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

use yw_domain::run::machine_project::{ProjectDraft, ProposalChoice};
use yw_run_local::RunFile;

use super::super::super::journal::Journal;
use super::super::super::sample::{record, with_settings};
use super::*;

/// Despite no run at all.
const NONE: Despite<'static> = Despite::These(&BTreeSet::new());

/// The settings that a person has, with a check under this command.
fn settings(command: &str) -> String {
    format!("# Mine.\n[[run.checks]]\nname = 'tests'\ncommand = '{command}'\n")
}

/// The repository `widgets` with settings and a project that proposes another check.
struct Desk {
    dir: tempfile::TempDir,
    principal: Principal,
}

impl Desk {
    fn new() -> Self {
        let desk = Self {
            dir: tempfile::tempdir().unwrap(),
            principal: Principal::from_env(&|_| None),
        };
        for name in ["widgets", "gadgets"] {
            let made = Command::new("git")
                .args(["init", "--quiet"])
                .arg(desk.dir.path().join(name))
                .status();
            assert!(made.unwrap().success());
        }
        let scripts = r#"{"scripts": {"lint": "true"}}"#;
        fs::write(desk.checkout().join("package.json"), scripts).unwrap();
        fs::create_dir(desk.kept("")).unwrap();
        fs::write(desk.kept("run.toml"), settings("true")).unwrap();
        desk
    }

    fn checkout(&self) -> PathBuf {
        self.dir.path().join("widgets")
    }

    /// The file `name` among those that yw keeps for the repository.
    fn kept(&self, name: &str) -> PathBuf {
        self.checkout().join(".git/yw").join(name)
    }

    fn text(&self) -> String {
        fs::read_to_string(self.kept("run.toml")).unwrap()
    }

    /// Writes down the open run `key` of the repository `of`, which began with the settings `file`.
    fn has_run(&self, key: &str, of: &str, file: &str) -> RunKey {
        let mut written = with_settings(record(Vec::new(), true), "");
        written.checkout = self.dir.path().join(of);
        written.policy.as_mut().unwrap().settings = RunFile::parse(file).unwrap().settings;
        let run = RunKey::parse(key).unwrap();
        let runs = self.dir.path().join("state/runs/acme");
        let journal = Journal::of(&runs, &run, self.principal.clone());
        journal.write(&written).unwrap();
        run
    }

    /// Takes the check that the project proposes. Before it is written, `meanwhile` happens.
    fn takes(
        &self,
        despite: &Despite<'_>,
        meanwhile: impl FnOnce(),
    ) -> Result<BTreeSet<RunKey>, NotPut> {
        let time = Duration::from_secs(20);
        let surveyed =
            Surveyed::around(&self.checkout(), &self.principal, time, |_| Ok(Vec::new()))
                .unwrap_or_else(|failure| panic!("{}", failure.message));
        let offers = surveyed.offers();
        let id = offers.all.first().unwrap().proposal.id.clone();
        let draft = ProjectDraft {
            proposals: BTreeMap::from([(id, ProposalChoice::Take)]),
            checks: Vec::new(),
        };
        let decided = offers.decide(&draft, None).unwrap();
        meanwhile();
        let place = surveyed.place.as_ref().unwrap();
        let state = self.dir.path().join("state");
        let runs = || OpenRuns::on_this_machine(&state, &place.dirs, &self.principal);
        surveyed.put_under(None, place, &decided, despite, runs, &self.principal)
    }
}

#[test]
fn the_runs_that_began_with_other_commands_are_named_before_these_change() {
    let desk = Desk::new();
    let run = desk.has_run("r-00000000000a", "widgets", &settings("true"));
    desk.has_run("r-00000000000b", "gadgets", &settings("true"));
    let other = BTreeSet::from([RunKey::parse("r-00000000000c").unwrap()]);
    for despite in [BTreeSet::new(), other] {
        let Err(NotPut::InTheWay(runs)) = desk.takes(&Despite::These(&despite), || {}) else {
            panic!("it was written, or refused for another reason");
        };
        let named: Vec<&RunKey> = runs.all().keys().collect();
        assert_eq!(named, [&run]);
        assert_eq!(desk.text(), settings("true"));
    }

    let in_the_way = desk.takes(&Despite::All, || {}).ok().unwrap();
    assert_eq!(in_the_way, BTreeSet::from([run]));
    assert!(desk.text().starts_with(&settings("true")));
    assert!(desk.text().contains("lint"));
}

#[test]
fn first_settings_name_the_runs_that_began_with_others_before_they_are_made() {
    let desk = Desk::new();
    let run = desk.has_run("r-00000000000a", "widgets", &settings("true"));
    fs::remove_file(desk.kept("run.toml")).unwrap();
    let Err(NotPut::InTheWay(runs)) = desk.takes(&NONE, || {}) else {
        panic!("they were made, or refused for another reason");
    };
    let named: Vec<&RunKey> = runs.all().keys().collect();
    assert_eq!(named, [&run]);
    assert!(!desk.kept("run.toml").exists());

    let in_the_way = desk.takes(&Despite::All, || {}).ok().unwrap();
    assert_eq!(in_the_way, BTreeSet::from([run]));
    assert!(desk.text().contains("lint"));
}

#[test]
fn what_changed_since_the_project_was_looked_at_is_not_written_over() {
    let desk = Desk::new();
    let other = settings("make test");
    let changed = desk.takes(&NONE, || {
        fs::write(desk.kept("run.toml"), &other).unwrap();
    });
    assert!(matches!(changed, Err(NotPut::Changed)));
    assert_eq!(desk.text(), other);

    let answers = desk.kept("init.toml");
    let answered = "version = 1\n[[answers]]\n";
    let unread = desk.takes(&NONE, || fs::write(&answers, answered).unwrap());
    assert!(matches!(unread, Err(NotPut::Failed(_))));
    assert_eq!(fs::read_to_string(&answers).unwrap(), answered);
    assert_eq!(desk.text(), other);
}

#[test]
fn settings_that_are_a_link_are_not_written_through() {
    let desk = Desk::new();
    let shared = desk.dir.path().join("shared.toml");
    fs::rename(desk.kept("run.toml"), &shared).unwrap();
    symlink(&shared, desk.kept("run.toml")).unwrap();
    assert!(matches!(desk.takes(&NONE, || {}), Err(NotPut::Linked)));
    assert_eq!(fs::read_to_string(&shared).unwrap(), settings("true"));
    assert!(!desk.kept("init.toml").exists());
}
