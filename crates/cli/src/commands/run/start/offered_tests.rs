//! What a machine offers of its runs and of what the forge tells.

use std::cell::Cell;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use yw_client::private_file::Principal;
use yw_domain::run::foreign_line::ForeignLine;
use yw_domain::run::starts::PullsRest;
use yw_run::{NamedPullRequest, PrState, RetargetError, RunKey, Step};
use yw_run_local::RunFile;

use super::super::super::super::journal::record::{Beginning, CiOutcome, Destination, Record};
use super::super::super::super::sample::{asked_for_in_a_pull, published, record};
use super::super::fork_code::tests::that_left;
use super::super::from_pull::tests::named;
use super::*;

const REPOSITORY: &str = "acme/widgets";

/// A forge that tells of one pull request, 7, and says of the others that it knows none.
struct Forge {
    stands: Result<PrState, ()>,
    asked: Cell<usize>,
}

/// Pull request 7, which stands so.
fn seventh(state: PrState) -> NamedPullRequest {
    let mut named = named("alice", false);
    named.pull_request.reference = "acme/widgets#7".parse().unwrap();
    NamedPullRequest { state, ..named }
}

fn silent() -> ForgeError {
    ForgeError::NotRun {
        program: "gh".to_owned(),
        source: io::Error::other("/srv/alice/bin/gh is busy"),
    }
}

impl PullRequests for Forge {
    fn open_pull_requests(&self, sought: &str) -> Result<OpenPullRequests, ForgeError> {
        self.stands.map_err(|()| silent())?;
        let mut found = seventh(PrState::Open).pull_request;
        found.title = ForeignLine::of(sought);
        Ok(open(vec![found], PullsRest::Nothing))
    }

    fn named_pull_request(&self, sought: &str) -> Result<NamedPullRequest, NamedPullError> {
        self.asked.set(self.asked.get() + 1);
        let state = self.stands.map_err(|()| silent())?;
        match sought {
            "acme/widgets#7" | "7" => Ok(seventh(state)),
            "acme/gadgets#7" => Err(NamedPullError::Elsewhere {
                named: sought.parse().unwrap(),
                repository: REPOSITORY.to_owned(),
            }),
            "99" => Err(NamedPullError::Unknown("acme/widgets#99".parse().unwrap())),
            _ => Err(NamedPullError::Unnamed),
        }
    }

    fn retarget(&self, _: &PrRef, _: &BranchName) -> Result<(), RetargetError> {
        panic!("nothing is changed for an offer")
    }
}

const fn forge(stands: Result<PrState, ()>) -> Forge {
    Forge {
        stands,
        asked: Cell::new(0),
    }
}

fn open(listed: Vec<PullRequest>, rest: PullsRest) -> OpenPullRequests {
    OpenPullRequests {
        listed,
        rest,
        signed_in: "alice".parse().unwrap(),
    }
}

/// A checkout of `acme/widgets` with the branch `alice/1-work`, which holds a commit more than the base, and the
/// runs written down on its machine.
struct Machine {
    dir: tempfile::TempDir,
    checkout: PathBuf,
    settings: RunSettings,
}

fn git(checkout: &Path, arguments: &[&str]) {
    let mut git = Command::new("git");
    let done = git.arg("-C").arg(checkout).args(arguments).status();
    assert!(done.unwrap().success(), "{arguments:?}");
}

impl Machine {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let checkout = dir.path().join("widgets");
        fs::create_dir(&checkout).unwrap();
        let commit = [
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "More",
        ];
        for arguments in [
            &["init", "-q", "-b", "alice/1-work"][..],
            &["config", "user.name", "Alice"],
            &["config", "user.email", "alice@example.com"],
            &commit,
            &["update-ref", "refs/remotes/origin/main", "HEAD"],
            &commit,
            &[
                "remote",
                "add",
                "origin",
                "https://github.com/acme/widgets.git",
            ],
        ] {
            git(&checkout, arguments);
        }
        let file =
            "[run]\nbase = 'origin/main'\n[[run.checks]]\nname = 'tests'\ncommand = 'true'\n";
        Self {
            dir,
            checkout,
            settings: RunFile::parse(file).unwrap().settings,
        }
    }

    /// Writes down the run `number` of its checkout, begun in that minute.
    fn has(&self, number: u32, record: Record) {
        self.has_of(&self.checkout, number, record);
    }

    /// The same with this `branch` for the run, which holds what `alice/1-work` holds.
    fn has_on(&self, branch: &str, number: u32, record: Record) {
        git(&self.checkout, &["branch", branch, "alice/1-work"]);
        let written = serde_json::to_string(&record).unwrap();
        let written = written.replace("alice/1-work", branch);
        self.has(number, serde_json::from_str(&written).unwrap());
    }

    /// The same of a run that worked in this `checkout`.
    fn has_of(&self, checkout: &Path, number: u32, record: Record) {
        let record = Record {
            checkout: checkout.to_owned(),
            destination: record
                .destination
                .or_else(|| Some(Destination::new(REPOSITORY, "main"))),
            ..record
        };
        let key: RunKey = format!("r-{number:012x}").parse().unwrap();
        let of_the_sample = record.progress.run.key().to_string();
        let written = serde_json::to_string(&record).unwrap();
        let record = written.replace(&of_the_sample, key.as_str());
        let record: Record = serde_json::from_str(&record).unwrap();
        let runs = self.dir.path().join("runs");
        let journal = Journal::of(&runs, &key, Principal::from_env(&|_| None));
        journal.write(&record).unwrap();
        let begun =
            format!("2026-01-02T03:{number:02}:05Z started for #1\n2026-01-03T03:00:05Z more\n");
        fs::write(runs.join(key.as_str()).join("activity"), begun).unwrap();
    }

    /// The runs that are offered where the forge told this of the open pull requests: each by its number,
    /// its branch and its pull request, and whether these are all.
    fn offers(
        &self,
        forge: &Forge,
        open: Option<&OpenPullRequests>,
    ) -> (Vec<(u64, String, Option<u64>)>, bool) {
        let told = open.map_or(Told::Nothing, |open| Told::Open(open, forge));
        self.offers_by(&told)
    }

    /// The same by what was `told` of the pull requests.
    fn offers_by(&self, told: &Told<'_>) -> (Vec<(u64, String, Option<u64>)>, bool) {
        let journals = Journal::all(
            &self.dir.path().join("runs"),
            &Principal::from_env(&|_| None),
        );
        let names = BranchNames::of(&journals);
        let place = Place {
            checkout: &self.checkout,
            settings: &self.settings,
            repository: Some(REPOSITORY),
            names: &names,
        };
        let (runs, are_all) = offered_runs(journals, &place, told);
        let told = |one: OfferedRun| {
            let number = one.run.as_str().strip_prefix("r-").unwrap().to_owned();
            let number = u64::from_str_radix(&number, 16).unwrap();
            (
                number,
                one.branch.to_string(),
                one.pull.map(|pull| pull.number()),
            )
        };
        (runs.into_iter().map(told).collect(), are_all)
    }
}

/// A run stopped before it published anything.
fn stopped() -> Record {
    record(vec![Step::Stopped], true)
}

fn waits() -> Record {
    published(CiOutcome::Accepted, false)
}

fn merged() -> Record {
    let mut record = waits();
    let merged = Step::Merged;
    record.progress.run = record
        .progress
        .run
        .after(merged, Default::default())
        .unwrap();
    record
}

/// The other reasons are those of a start from the run, which the same judgement refuses.
#[test]
fn only_runs_with_work_that_another_can_begin_from_are_offered() {
    let from_a_fork = |record: Record| {
        let Beginning::Pull(mut then) = asked_for_in_a_pull() else {
            panic!("it begins from a pull request");
        };
        then.from_fork = true;
        Record {
            beginning: Some(Beginning::Pull(then)),
            ..record
        }
    };
    let elsewhere = Record {
        destination: Some(Destination::new("acme/gadgets", "main")),
        ..stopped()
    };
    for (case, run, is_offered) in [
        ("it ended and its branch is here", stopped(), true),
        ("it works still", record(Vec::new(), true), false),
        ("its work goes to another repository", elsewhere, false),
        ("it has the code of a fork", from_a_fork(stopped()), false),
        ("it shows the code of a fork", from_a_fork(waits()), false),
    ] {
        let machine = Machine::new();
        machine.has(1, run);
        let offered = is_offered.then(|| (1, "alice/1-work".to_owned(), None));
        let offers = machine.offers(&forge(Err(())), None);
        assert_eq!(offers, (offered.into_iter().collect(), true), "{case}");
    }
    let its_base = ["update-ref", "refs/remotes/origin/main", "alice/1-work"];
    for (case, change) in [
        ("its branch is gone", &["branch", "-m", "main"][..]),
        ("its base holds all of its branch", &its_base),
    ] {
        let machine = Machine::new();
        machine.has(1, stopped());
        git(&machine.checkout, change);
        let offers = machine.offers(&forge(Err(())), None);
        assert_eq!(offers, (Vec::new(), true), "{case}");
    }
}

/// The runs of all clones are written down together, and the one here has a branch of that name too.
#[test]
fn a_run_that_left_its_work_in_another_clone_is_not_offered_unless_it_shows_it() {
    let (here, other) = (Machine::new(), Machine::new());
    here.has_of(&other.checkout, 1, stopped());
    here.has_of(&here.dir.path().join("gone"), 2, stopped());
    here.has_of(&other.checkout, 3, waits());
    let shown = (3, "alice/1-work".to_owned(), Some(7));
    let offers = here.offers(&forge(Err(())), None);
    assert_eq!(offers, (vec![shown], true));
}

/// A run that begins from one with a pull request has to read that from the forge.
#[test]
fn a_machine_that_cannot_ask_the_forge_offers_no_run_with_a_pull_request() {
    for (run, offered, are_all) in [
        (stopped(), true, true),
        (waits(), false, false),
        (merged(), false, true),
    ] {
        let machine = Machine::new();
        machine.has(1, run);
        let offered = offered.then(|| (1, "alice/1-work".to_owned(), None));
        let offers = machine.offers_by(&Told::Unasked);
        assert_eq!(offers, (offered.into_iter().collect(), are_all));
    }
}

/// The forge is asked only about a pull request that is not in the list and may be open all the same.
#[test]
fn a_run_with_a_pull_request_is_offered_while_that_is_open_as_far_as_the_forge_told() {
    let listed = || vec![seventh(PrState::Open).pull_request];
    let shown = || vec![(1, "alice/rates".to_owned(), Some(7))];
    let by_the_journal = vec![(1, "alice/1-work".to_owned(), Some(7))];
    let whole = PullsRest::Nothing;
    let cut = PullsRest::More;
    for (case, run, stands, told, offered, asked) in [
        (
            "it is listed",
            waits(),
            Err(()),
            Some((listed(), cut)),
            (shown(), true),
            0,
        ),
        (
            "none but others are open",
            waits(),
            Err(()),
            Some((Vec::new(), whole)),
            (Vec::new(), true),
            0,
        ),
        (
            "it is open and not listed",
            waits(),
            Ok(PrState::Open),
            Some((Vec::new(), cut)),
            (shown(), true),
            1,
        ),
        (
            "it was merged since",
            waits(),
            Ok(PrState::Merged),
            Some((Vec::new(), cut)),
            (Vec::new(), true),
            1,
        ),
        (
            "nobody says how it stands",
            waits(),
            Err(()),
            Some((Vec::new(), cut)),
            (Vec::new(), false),
            1,
        ),
        (
            "the forge told nothing",
            waits(),
            Err(()),
            None,
            (by_the_journal, true),
            0,
        ),
        (
            "it was merged as is written here",
            merged(),
            Err(()),
            None,
            (Vec::new(), true),
            0,
        ),
    ] {
        let machine = Machine::new();
        machine.has(1, run);
        let forge = forge(stands);
        let open = told.map(|(listed, rest)| open(listed, rest));
        assert_eq!(machine.offers(&forge, open.as_ref()), offered, "{case}");
        assert_eq!(forge.asked.get(), asked, "{case}");
    }
}

#[test]
fn the_fifty_runs_that_were_started_last_are_offered_with_a_word_that_there_are_more() {
    let machine = Machine::new();
    let has = |number| machine.has_on(&format!("alice/{number}-more"), number, stopped());
    (1..=50).for_each(has);
    let offers = || {
        let (runs, are_all) = machine.offers(&forge(Err(())), None);
        let numbers: Vec<u64> = runs.into_iter().map(|(number, ..)| number).collect();
        (numbers, are_all)
    };
    assert_eq!(offers(), ((1..=50).rev().collect(), true));
    has(51);
    assert_eq!(offers(), ((2..=51).rev().collect(), false));
}

/// The branch of the first one was gone before the second got its name.
#[test]
fn of_two_runs_with_one_name_for_their_branches_only_the_later_one_is_offered() {
    let machine = Machine::new();
    machine.has(1, stopped());
    machine.has(2, stopped());
    let later = (2, "alice/1-work".to_owned(), None);
    assert_eq!(machine.offers(&forge(Err(())), None), (vec![later], true));
}

#[test]
fn a_branch_with_the_code_of_a_fork_is_not_offered_for_a_base() {
    let fork_runs = that_left("alice/1-work", None, "r-00000000000a");
    let names = ["main", "alice/1-work", "release/2"].map(|name| name.parse().unwrap());
    let bases = Bases {
        names: names.to_vec(),
        are_all: true,
    };
    let (offered, are_all) = offered_branches(Some(bases), REPOSITORY, &fork_runs);
    let offered: Vec<_> = offered.iter().map(BranchName::as_str).collect();
    assert_eq!((offered, are_all), (vec!["main", "release/2"], true));
}

#[test]
fn what_a_person_types_is_the_name_of_a_pull_request_or_a_part_of_what_is_written_of_some() {
    let pulls = |forge: &Forge, sought: &str| {
        let sought = SoughtPull::parse(sought).unwrap();
        let open = forge.open_pull_requests("");
        let offered = |pull: &PullRequest, state, signed_in: &ExternalLogin| {
            let none = ForkRuns::default();
            from_pull::offered(pull.clone(), state, signed_in, &none, |_| false)
        };
        offered_pulls(forge, Some(&sought), &open, offered, &[])
    };
    let titles = |pulls: OfferedPulls| {
        let OfferedPulls::Listed {
            pulls,
            rest: PullsRest::Nothing,
        } = pulls
        else {
            panic!("{pulls:?}");
        };
        pulls
            .into_iter()
            .map(|pull| pull.title.to_string())
            .collect::<Vec<_>>()
    };
    let there = forge(Ok(PrState::Closed));
    assert_eq!(titles(pulls(&there, "7")), ["Round the rates"]);
    assert_eq!(titles(pulls(&there, "half a cent")), ["half a cent"]);

    let gone = forge(Err(()));
    for (forge, sought, says) in [
        (
            &there,
            "acme/gadgets#7",
            "is not a pull request of acme/widgets.",
        ),
        (&there, "99", "There is no pull request acme/widgets#99"),
        (&gone, "7", "The pull requests could not be read"),
    ] {
        let OfferedPulls::Unread { why } = pulls(forge, sought) else {
            panic!("{sought} is told");
        };
        assert!(why.as_str().contains(says), "{why}");
        assert!(!why.as_str().contains("/srv/"), "{why}");
    }
}
