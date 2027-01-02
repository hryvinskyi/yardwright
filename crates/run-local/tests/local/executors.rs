//! Commands of a run that run in another place than this machine, with a real program that lends it. The
//! place is a folder here, so that a test sees what is in it.

use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;

use yw_run::output::OutputStage;
use yw_run::{RunKey, Workplace};
use yw_run_local::{
    Checked, CheckedOutcome, Checker, Environment, Executors, Extensions, LentPlaces, Owner, Place,
    RunFile, RunSettings, StageRecords,
};

use crate::extensions::finder;
use crate::programs::write_program;
use crate::trees::{Bench, branch, key};

/// Lends the folder `place` beside itself. A file there of one of these names changes what it does:
/// `lacks` is what it says of the place, `breaks` has it fail, `lost` has each command be lost, and `stays`
/// has the place be kept.
const LENDS: &str = r#"#!/usr/bin/perl
use strict; use warnings; use JSON::PP; use File::Basename;
my $home = dirname(__FILE__); my $line = <STDIN>; my $asked = decode_json($line);
open(my $log, '>>', "$home/asked"); print $log $line; close($log);
my ($does, $of) = ($asked->{method}, $asked->{params});
sub says { print encode_json({ jsonrpc => '2.0', id => $asked->{id}, result => $_[0] }), "\n"; exit 0; }
sub there { return -e "$home/$_[0]"; }
my $place = "$home/place";
if ($does eq 'provide') {
  says({ outcome => 'broken', reason => 'no answer from the host' }) if there('breaks');
  unless (-d $place) { mkdir $place; open(my $out, '>', "$place/.handle"); print $out "$$\n"; close($out); }
  system('cp', '-R', "$of->{tree}/refund.rs", $place);
  open(my $in, '<', "$place/.handle"); my $handle = <$in>; chomp $handle;
  says({ outcome => 'ready', handle => $handle, offers => { tools => { php => there('lacks') ? '8.1.2' : '8.3.12' } } });
}
if ($does eq 'execute') {
  says({ outcome => 'lost', reason => 'the host went down' }) if there('lost') || !-d $place;
  my $pid = fork();
  if (!$pid) {
    chdir $place; open(STDIN, '<', '/dev/null'); open(STDOUT, '>&', \*STDERR);
    %ENV = (PATH => $ENV{PATH}, %{ $of->{variables} }); exec('sh', '-c', $of->{command});
  }
  waitpid($pid, 0);
  says({ outcome => 'ended', status => $? >> 8 });
}
says({ outcome => 'kept', reason => 'the host is busy' }) if there('stays');
system('rm', '-rf', $place);
says({ outcome => 'released' });
"#;

const SETTINGS: &str = r#"
[run]
variables = ["SHOP_TOKEN"]
[[run.executors]]
name = "php"
extension = "example.place"
needs = { tools = { php = "8.3" } }
[[run.prepare]]
name = "build"
command = "echo built >> built"
on = "php"
[[run.checks]]
name = "tests"
command = "cat refund.rs; echo token $SHOP_TOKEN; test \"$(cat built)\" = built"
on = "php"
[[run.clean_up]]
name = "stop"
command = "touch \"$SHOP_TOKEN\""
on = "php"
"#;

struct Lab {
    bench: Bench,
    settings: RunSettings,
    place: Workplace,
    /// The folder of the run.
    run: &'static str,
}

/// What a process of yw does with the places: each has to find them again by itself.
impl Lab {
    fn new() -> Self {
        let bench = Bench::new();
        let home = bench.dir.path().join("lender");
        fs::create_dir(&home).unwrap();
        write_program(&home.join("lend"), "");
        fs::write(home.join("lend"), LENDS).unwrap();
        fs::write(
            home.join("extension.toml"),
            "contract = 1\nid = \"example.place\"\nversion = \"1.0.0\"\nprotocols = [1]\n\
             program = \"lend\"\noperations = [\"provide\", \"execute\", \"release\"]\n\
             [settings]\nhost = { type = \"text\" }\n",
        )
        .unwrap();
        let manifest = home.join("extension.toml");
        let sources = format!(
            "[[run.extensions]]\nmanifest = \"{}\"\n",
            manifest.display()
        );
        let settings = RunFile::parse(&format!("{SETTINGS}{sources}"))
            .unwrap()
            .settings;
        let place = bench
            .trees
            .make(&key("r-1"), &branch(), "origin/main")
            .unwrap();
        fs::write(place.tree.join("refund.rs"), "first\n").unwrap();
        bench.trees.commit(&place.tree, "First").unwrap();
        Self {
            bench,
            settings,
            place,
            run: "run",
        }
    }

    fn home(&self) -> PathBuf {
        self.bench.dir.path().join("lender")
    }

    fn records(&self) -> PathBuf {
        self.bench.dir.path().join(self.run).join("records")
    }

    /// Does this in a new process of yw.
    fn by<T>(&self, does: impl FnOnce(&Checker<'_>, Place<'_>) -> T) -> T {
        let own = |name: &str| match name {
            "SHOP_TOKEN" => Some("t-4711".into()),
            other => std::env::var_os(other),
        };
        let trees = &self.bench.trees;
        let found = Extensions::find(&self.settings, trees, &finder("1"), &[], &own).unwrap();
        fs::create_dir_all(self.records()).unwrap();
        let executors = Executors::new(&self.settings, &found, trees, &self.records());
        let records = StageRecords::make(
            &self.records(),
            "stage".to_owned(),
            OutputStage::Checking,
            1,
        )
        .unwrap();
        let environment = Environment::new(&own, &self.settings.variables);
        let checker = Checker::new(environment, Duration::from_millis(300), Arc::default())
            .with_executors(&executors)
            .trying_again_after(vec![Duration::from_millis(10)]);
        let run = RunKey::parse("r-1").unwrap();
        let place = Place {
            owner: Owner::run(&run),
            tree: &self.place.tree,
            records: &records,
        };
        does(&checker, place)
    }

    fn checks(&self, checker: &Checker<'_>, place: Place<'_>) -> Checked {
        let checks: Vec<_> = self
            .settings
            .checks
            .iter()
            .map(|check| check.command().unwrap().clone())
            .collect();
        checker.run(&checks, place, Duration::from_secs(60))
    }

    fn prepares(&self) {
        let prepared = self.by(|checker, place| {
            checker.run(&self.settings.prepare, place, Duration::from_secs(60))
        });
        assert_eq!(said(&prepared), (true, String::new()));
    }

    /// The requests that the program got so far.
    fn requests(&self) -> Vec<Value> {
        let asked = fs::read_to_string(self.home().join("asked")).unwrap_or_default();
        let asked = asked
            .lines()
            .map(|line| serde_json::from_str(line).unwrap());
        asked.collect()
    }

    /// The operations that the program was asked for so far.
    fn asked(&self) -> Vec<String> {
        let asked = self.requests().into_iter();
        let asked = asked.map(|asked| asked["method"].as_str().unwrap().to_owned());
        asked.collect()
    }

    /// What each request for this operation says of the place.
    fn said_to(&self, operation: &str, key: &str) -> Vec<String> {
        let asked = self.requests().into_iter();
        let asked = asked.filter(|asked| asked["method"] == operation);
        let said = asked.map(|asked| asked["params"][key].to_string());
        said.collect()
    }

    fn is_set_to(&mut self, host: &str) {
        let settings = serde_json::json!({ "host": host });
        self.settings.executors[0].settings = serde_json::from_value(settings).unwrap();
    }

    fn lent(&self) -> usize {
        LentPlaces::beside(&self.records()).all().unwrap().len()
    }

    fn is_told(&self, file: &str) {
        fs::write(self.home().join(file), "").unwrap();
    }

    fn is_no_more_told(&self, file: &str) {
        fs::remove_file(self.home().join(file)).unwrap();
    }

    fn gives_up(&self) -> Vec<String> {
        self.by(|checker, place| {
            let left = checker.give_up_places(place, Duration::from_secs(60));
            left.unwrap().into_iter().map(|left| left.why).collect()
        })
    }
}

/// Whether all checks passed, and the output of the first; or why they said nothing.
fn said(checked: &Checked) -> (bool, String) {
    match &checked.outcome {
        CheckedOutcome::Ran(checks) => (checks.passed(), checks.all()[0].output.clone()),
        other => panic!("{other:?}"),
    }
}

fn held_up(checked: &Checked) -> &str {
    match &checked.outcome {
        CheckedOutcome::HeldUp(why) => why,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_command_runs_in_the_place_that_was_prepared_on_the_work_as_it_is_committed() {
    let lab = Lab::new();
    lab.prepares();
    assert!(!lab.place.tree.join("built").exists());

    fs::write(lab.place.tree.join("refund.rs"), "second\n").unwrap();
    lab.bench.trees.commit(&lab.place.tree, "Second").unwrap();
    let checked = lab.by(|checker, place| {
        let checked = lab.checks(checker, place);
        assert_eq!(said(&lab.checks(checker, place)), said(&checked));
        checked
    });
    assert_eq!(said(&checked), (true, "second\ntoken t-4711".to_owned()));
    // A place that stands with the work in it is not asked for again.
    let asked = ["provide", "execute", "provide", "execute", "execute"];
    assert_eq!(lab.asked(), asked);
    assert_eq!(lab.lent(), 1);
}

#[test]
fn no_file_that_is_kept_of_a_call_holds_what_the_variables_do() {
    let lab = Lab::new();
    lab.prepares();
    let holding = |text: &str| {
        let found = Command::new("grep")
            .args(["-rl", text, "."])
            .current_dir(lab.records())
            .output();
        String::from_utf8(found.unwrap().stdout).unwrap()
    };
    assert!(holding("status").contains("placed"));
    assert_eq!(holding("t-4711"), "");
}

#[test]
fn a_place_that_was_made_anew_is_prepared_again_before_the_next_command() {
    let lab = Lab::new();
    lab.prepares();
    fs::remove_dir_all(lab.home().join("place")).unwrap();
    let checked = lab.by(|checker, place| lab.checks(checker, place));
    assert_eq!(said(&checked), (true, "first\ntoken t-4711".to_owned()));
}

#[test]
fn a_command_whose_place_is_not_there_says_nothing_of_the_work_and_does_not_run_here() {
    for (told, why, times) in [
        ("breaks", "no answer from the host", 2),
        ("lost", "the host went down", 2),
        // To ask once more for what cannot be changes nothing.
        ("lacks", "php", 1),
    ] {
        let mut lab = Lab::new();
        lab.is_told(told);
        let here = lab.place.tree.join("here");
        lab.settings.prepare[0].command = format!("touch '{}'", here.display());
        let checked = lab.by(|checker, place| {
            checker.run(&lab.settings.prepare, place, Duration::from_secs(60))
        });
        let says = held_up(&checked);
        assert!(
            says.contains("the executor 'php'") && says.contains(why),
            "{says}"
        );
        assert!(!here.exists(), "{told}");
        let tried = lab
            .asked()
            .iter()
            .filter(|asked| *asked == "provide")
            .count();
        assert_eq!(tried, times, "{told}");
        // It may stand for all that is known.
        assert_eq!(lab.lent(), 1, "{told}");
    }

    let lab = Lab::new();
    let alone = Checker::new(
        Environment::new(&|name| std::env::var_os(name), &[]),
        Duration::from_millis(300),
        Arc::default(),
    );
    let checked = lab.by(|_, place| lab.checks(&alone, place));
    assert!(held_up(&checked).contains("'php'"), "{checked:?}");
}

#[test]
fn a_place_is_given_up_once_it_is_asked_to_and_what_stays_can_be_asked_for_again() {
    let lab = Lab::new();
    lab.prepares();
    let cleaned = lab.by(|checker, place| {
        checker.clean_up(&lab.settings.clean_up, place, Duration::from_secs(60))
    });
    assert!(cleaned.is_empty(), "{cleaned:?}");
    assert!(lab.home().join("place/t-4711").exists());

    lab.is_told("stays");
    assert_eq!(lab.gives_up(), ["the host is busy"]);
    assert_eq!(lab.lent(), 1);
    lab.is_no_more_told("stays");
    assert_eq!(lab.gives_up(), [""; 0]);
    assert_eq!(lab.lent(), 0);
    assert!(!lab.home().join("place").exists());

    // Nothing is made to be cleaned up, and nobody is asked for what is not there.
    let asked = lab.asked();
    let cleaned = lab.by(|checker, place| {
        checker.clean_up(&lab.settings.clean_up, place, Duration::from_secs(60))
    });
    assert!(cleaned.is_empty(), "{cleaned:?}");
    assert_eq!(lab.gives_up(), [""; 0]);
    assert_eq!(lab.asked(), asked);
}

#[test]
fn a_place_that_was_asked_for_and_never_heard_of_is_given_up_too() {
    let lab = Lab::new();
    lab.is_told("breaks");
    let checked = lab.by(|checker, place| lab.checks(checker, place));
    assert!(held_up(&checked).contains("no answer"));
    assert_eq!(lab.gives_up(), [""; 0]);
    assert_eq!(lab.asked().last().unwrap(), "release");
    assert_eq!(lab.lent(), 0);
}

#[test]
fn a_command_that_prepares_the_place_and_fails_runs_once_and_keeps_no_other_from_running() {
    let mut lab = Lab::new();
    lab.settings.prepare[0].command = "exit 3".to_owned();
    let mut second = lab.settings.prepare[0].clone();
    "fill".clone_into(&mut second.name);
    "touch filled".clone_into(&mut second.command);
    lab.settings.prepare.push(second);
    let prepared =
        lab.by(|checker, place| checker.run(&lab.settings.prepare, place, Duration::from_secs(60)));
    let CheckedOutcome::Ran(checks) = &prepared.outcome else {
        panic!("{prepared:?}");
    };
    let passed: Vec<bool> = checks.all().iter().map(|check| check.passed).collect();
    assert_eq!(passed, [false, true]);
    assert_eq!(lab.asked(), ["provide", "execute", "execute"]);

    // A check has nothing to judge in a place that is not prepared, and nobody asks for the place again.
    let checked = lab.by(|checker, place| lab.checks(checker, place));
    assert!(held_up(&checked).contains("'build', which prepares it, failed"));
    assert_eq!(lab.said_to("execute", "command").len(), 3);
}

/// Git says that nothing changed there.
#[test]
fn work_that_git_is_told_to_overlook_changes_of_goes_to_no_place() {
    let lab = Lab::new();
    let marked = Command::new("git")
        .args(["update-index", "--assume-unchanged", "refund.rs"])
        .current_dir(&lab.place.tree)
        .status();
    assert!(marked.unwrap().success());
    fs::write(lab.place.tree.join("refund.rs"), "never committed\n").unwrap();
    let checked = lab.by(|checker, place| lab.checks(checker, place));
    assert!(
        held_up(&checked).contains("git is told not to look"),
        "{checked:?}"
    );
    assert!(lab.asked().is_empty());
}

#[test]
fn a_place_is_given_up_with_the_settings_it_was_lent_by_also_when_there_are_others_since() {
    let mut lab = Lab::new();
    lab.is_set_to("one");
    lab.prepares();
    lab.is_set_to("two");
    lab.prepares();
    let names = lab.said_to("provide", "name");
    assert_ne!(names[0], names[1]);
    assert_eq!(lab.gives_up(), [""; 0]);
    assert_eq!(lab.said_to("release", "name"), names);
    let hosts = [r#"{"host":"one"}"#, r#"{"host":"two"}"#];
    assert_eq!(lab.said_to("release", "settings"), hosts);
}

/// They can have the same tree, one after the other.
#[test]
fn no_run_has_or_gives_up_the_place_of_another() {
    let mut lab = Lab::new();
    lab.prepares();
    lab.run = "another run";
    lab.prepares();
    let names = lab.said_to("provide", "name");
    assert_ne!(names[0], names[1]);
    assert_eq!(lab.gives_up(), [""; 0]);
    assert_eq!(lab.said_to("release", "name"), names[1..]);
    lab.run = "run";
    assert_eq!(lab.lent(), 1);
}

#[test]
fn nothing_cleans_up_in_a_place_that_lacks_what_the_commands_need() {
    let lab = Lab::new();
    lab.is_told("lacks");
    lab.by(|checker, place| lab.checks(checker, place));
    let cleaned = lab.by(|checker, place| {
        checker.clean_up(&lab.settings.clean_up, place, Duration::from_secs(60))
    });
    assert!(cleaned.is_empty(), "{cleaned:?}");
    assert_eq!(lab.asked(), ["provide"]);
}
