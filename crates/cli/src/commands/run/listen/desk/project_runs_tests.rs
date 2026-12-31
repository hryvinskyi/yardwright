use std::collections::BTreeMap;
use std::fs::{self, File};
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use yw_client::private_file::Principal;
use yw_run_local::{RunFile, Stage, StageMetric};

use super::super::super::super::journal::record::Policy;
use super::super::super::super::sample::record;
use super::*;

#[test]
fn a_run_that_began_since_the_machine_was_looked_at_counts_as_one_at_work() {
    let dir = tempfile::tempdir().unwrap();
    let checkout = dir.path().join("widgets");
    fs::create_dir_all(checkout.join(".git")).unwrap();
    let dirs = GitDirs::at(&checkout).unwrap();
    let principal = Principal::from_env(&|_| None);
    let runs = Runs::new(dir.path().join("runs"), principal, PathBuf::from("yw"));
    // An older yw wrote it down, which marks nothing.
    let mut written = record(Vec::new(), true);
    written.checkout = checkout;
    let run = written.progress.run.key().clone();
    runs.journal(&run).write(&written).unwrap();
    let led_by_an_older_yw = |known: BTreeSet<RunKey>| {
        let project = ProjectRuns {
            runs: runs.clone(),
            over: BTreeSet::new(),
            known,
            driven: BTreeSet::new(),
        };
        let open = project.unfinished(&dirs);
        [
            project.at_work(&dirs).led_by_an_older_yw,
            open.led_by_an_older_yw,
            open.agents.led_by_an_older_yw,
        ]
    };
    let new = BTreeSet::from([run]);
    let in_every_way = [new.clone(), new.clone(), new.clone()];
    assert_eq!(led_by_an_older_yw(BTreeSet::new()), in_every_way);
    assert_eq!(led_by_an_older_yw(new), <[BTreeSet<_>; 3]>::default());
}

/// A stage of a run, the program of its agent and the model that this one reported.
type Told<'a> = (Stage, Option<&'a str>, Option<&'a str>);

/// The implementer in the program `Alpha`, which reported this `model`.
const fn by_alpha(model: &str) -> Told<'_> {
    (Stage::Implementing, Some("Alpha"), Some(model))
}

/// The runs of a machine with the repositories `widgets` and `gadgets`.
struct Machine {
    dir: tempfile::TempDir,
    runs: Runs,
    written: u32,
}

impl Machine {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        for name in ["widgets", "gadgets"] {
            fs::create_dir_all(dir.path().join(name).join(".git")).unwrap();
        }
        let principal = Principal::from_env(&|_| None);
        let runs = Runs::new(dir.path().join("runs"), principal, PathBuf::from("yw"));
        Self {
            dir,
            runs,
            written: 0,
        }
    }

    /// Writes a run down after all the others, which works with `Alpha` and `Beta` now, with its stages:
    /// the program of the agent in each, and the model that was reported there. Returns its file.
    fn writes(&mut self, repository: &str, stages: &[Told<'_>]) -> PathBuf {
        let checks = "[[run.checks]]\nname = 'tests'\ncommand = 'true'";
        let mut written = record(Vec::new(), true);
        written.checkout = self.dir.path().join(repository);
        written.policy = Some(Policy {
            settings: RunFile::parse(checks).unwrap().settings,
            base_chosen: false,
            implementer: "Alpha".to_owned(),
            reviewer: "Beta".to_owned(),
            isolations: BTreeMap::new(),
            extensions: Vec::new(),
        });
        for (stage, program, model) in stages {
            let mut metric = StageMetric::started(*stage, 0, None);
            metric.program = program.map(str::to_owned);
            metric.reported_model = model.map(str::to_owned);
            written.stages.push(metric);
        }
        self.written += 1;
        // Its key says nothing of when it was written.
        let run = RunKey::parse(&format!("r-{:012x}", 0xffff - self.written)).unwrap();
        self.runs.journal(&run).write(&written).unwrap();
        let file = self.dir.path().join("runs").join(run.as_str());
        let file = file.join("run.json");
        let at = SystemTime::UNIX_EPOCH + Duration::from_secs(u64::from(self.written));
        let open = File::options().write(true).open(&file).unwrap();
        open.set_modified(at).unwrap();
        file
    }

    /// What is told to have been reported in the repository `widgets`, when all the runs are over.
    fn told(&self) -> Vec<(String, String)> {
        let journals = self.runs.all().into_iter();
        let project = ProjectRuns {
            runs: self.runs.clone(),
            over: journals.map(|journal| journal.key().clone()).collect(),
            known: BTreeSet::new(),
            driven: BTreeSet::new(),
        };
        let dirs = GitDirs::at(&self.dir.path().join("widgets")).unwrap();
        let reported = project.at_work(&dirs).reported.into_iter();
        reported
            .map(|one| (one.program.to_string(), one.model.to_string()))
            .collect()
    }
}

fn told(all: &[(&str, &str)]) -> Vec<(String, String)> {
    all.iter()
        .map(|(program, model)| ((*program).to_owned(), (*model).to_owned()))
        .collect()
}

#[test]
fn the_models_that_programs_reported_in_the_runs_of_the_repository_are_told_newest_first() {
    let mut machine = Machine::new();
    machine.writes("widgets", &[by_alpha("example-old")]);
    machine.writes("gadgets", &[by_alpha("example-foreign")]);
    machine.writes(
        "widgets",
        &[
            by_alpha("example-model"),
            (Stage::Checking, None, None),
            (Stage::Reviewing, Some("Beta"), Some("example-review")),
            by_alpha("no model"),
        ],
    );
    let broken = machine.writes("widgets", &[by_alpha("example-lost")]);
    fs::write(broken, "{").unwrap();
    assert_eq!(
        machine.told(),
        told(&[
            ("Beta", "example-review"),
            ("Alpha", "example-model"),
            ("Alpha", "example-old"),
        ])
    );
}

#[test]
fn what_was_reported_in_a_run_with_many_written_after_it_is_not_told() {
    let mut machine = Machine::new();
    machine.writes("widgets", &[by_alpha("example-old")]);
    machine.writes("widgets", &[by_alpha("example-model")]);
    for _ in 1..MOST_READ {
        machine.writes("widgets", &[]);
    }
    assert_eq!(machine.told(), told(&[("Alpha", "example-model")]));
}

#[test]
fn a_model_belongs_to_the_program_that_reported_it_also_once_the_run_works_with_another() {
    let mut machine = Machine::new();
    let by_gamma = |stage, model| (stage, Some("Gamma"), Some(model));
    machine.writes(
        "widgets",
        &[
            // An older yw wrote this one down, which says nothing of its program.
            (Stage::Implementing, None, Some("example-unknown")),
            by_gamma(Stage::Implementing, "example-before"),
            by_alpha("example-model"),
            by_gamma(Stage::Reviewing, "example-review"),
        ],
    );
    assert_eq!(
        machine.told(),
        told(&[
            ("Gamma", "example-review"),
            ("Alpha", "example-model"),
            ("Gamma", "example-before"),
        ])
    );
}
