use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::PathBuf;
use std::process::Command;

use yw_client::ClientOptions;
use yw_domain::run::machine_pipelines::DescribedStep;
use yw_domain::run::pipeline::StepOutcome;

use super::*;
use crate::context::Context;
use crate::output::Printer;

/// A file as its owner wrote it. What the agent finds decides whether it works.
const WRITTEN: &str = "# Ours.\ncontract = 2\ntitle = \"Look first\"\n\n\
    [[steps]]\nname = \"look\"\ndoes = \"answer\"\ninstructions = \"Look.\"\noutcomes = [\"bug\", \"none\"]\n\n\
    [[steps]]\nname = \"mend\"\ndoes = \"work\"\nwhen = { look = [\"bug\"] }\n\n\
    [[steps]]\nname = \"checks\"\ndoes = \"checks\"\nwhen = { look = [\"bug\"] }\n";

/// A checkout without run settings, in which the pipeline `sorted` says [`WRITTEN`].
struct Checkout {
    dir: tempfile::TempDir,
    setups: Setups,
}

impl Checkout {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let made = Command::new("git")
            .args(["init", "-q"])
            .arg(dir.path())
            .status();
        assert!(made.unwrap().success());
        let printer = Printer::new(false, false);
        let cwd = dir.path().to_owned();
        let ctx = Context::new(HashMap::new(), cwd, printer, ClientOptions::default());
        let setups = Setups::here(&ctx).unwrap();
        let checkout = Self { dir, setups };
        fs::create_dir_all(checkout.file("sorted").parent().unwrap()).unwrap();
        fs::write(checkout.file("sorted"), WRITTEN).unwrap();
        checkout
    }

    fn file(&self, name: &str) -> PathBuf {
        let directory = self.dir.path().join(".git/yw/pipelines");
        directory.join(format!("{name}.toml"))
    }

    fn says(&self, name: &str) -> String {
        fs::read_to_string(self.file(name)).unwrap()
    }

    fn shows(&self, name: &str, version: Option<u32>) -> ShownPipeline {
        let name = named(name);
        let want = PipelinesWant::Read {
            name: Some(name),
            version,
            gives_up: None,
        };
        match self.setups.pipelines(want).answer {
            PipelinesAnswer::Stands(shown) => *shown,
            other => panic!("{other:?}"),
        }
    }

    fn changes(
        &self,
        key: &str,
        name: &str,
        seen: Option<DescriptionDigest>,
        wanted: DescriptionDraft,
    ) -> Told<PipelinesAnswer> {
        self.setups.pipelines(PipelinesWant::Change {
            key: key.parse().unwrap(),
            name: named(name),
            seen,
            wanted,
        })
    }

    fn looks(&self, draft: DescriptionDraft, supposed: SupposedOfRun) -> LookedAtDraft {
        let name = named("sorted");
        let want = PipelinesWant::Look {
            name,
            draft,
            supposed,
        };
        match self.setups.pipelines(want).answer {
            PipelinesAnswer::Looked(looked) => *looked,
            other => panic!("{other:?}"),
        }
    }
}

fn named(name: &str) -> PipelineName {
    PipelineName::parse(name).unwrap()
}

fn text(text: &str) -> DescriptionDraft {
    DescriptionDraft::Text(text.to_owned())
}

fn refusal(told: Told<PipelinesAnswer>) -> DescriptionRefusal {
    match told.answer {
        PipelinesAnswer::Refused(refusal) => refusal,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_machine_names_every_pipeline_with_what_keeps_a_run_from_following_it() {
    let checkout = Checkout::new();
    fs::write(checkout.file("broken"), "contract = 1\n").unwrap();
    let read = PipelinesWant::Read {
        name: None,
        version: None,
        gives_up: None,
    };
    let PipelinesAnswer::Listed(listed) = checkout.setups.pipelines(read).answer else {
        panic!("the pipelines are not listed");
    };
    let told = |name: &str| {
        let mut pipelines = listed.pipelines.iter();
        let one = pipelines.find(|one| one.name == named(name)).unwrap();
        (one.unfit.is_some(), one.has_file, one.can_change)
    };
    assert_eq!(told("feature"), (false, false, false));
    assert_eq!(told("plan-first"), (false, false, true));
    assert_eq!(told("sorted"), (false, true, true));
    assert_eq!(told("broken"), (true, true, true));
    // It is shown all the same, for the person to mend it.
    let broken = checkout.shows("broken", None);
    assert_eq!(broken.text, "contract = 1\n");
    assert!(matches!(broken.reads, ReadDescription::Unfit(_)));
}

#[test]
fn a_change_is_made_once_to_the_text_that_was_shown_and_what_it_wrote_over_can_be_had_back() {
    let checkout = Checkout::new();
    let shown = checkout.shows("sorted", None);
    let quicker = WRITTEN.replace("Look first", "Look quickly");
    let change = |key: &str| checkout.changes(key, "sorted", shown.digest.clone(), text(&quicker));
    let told = change("k-1");
    assert!(
        told.news
            .unwrap()
            .contains("sorted was changed from the browser")
    );
    assert_eq!(checkout.says("sorted"), quicker);

    // The answer was lost, and the page asks for the same again.
    let again = change("k-1");
    assert!(matches!(again.answer, PipelinesAnswer::Stands(_)));
    assert!(again.news.is_none());
    let DescriptionRefusal::Changed(stands) = refusal(change("k-2")) else {
        panic!("a text that was not shown was written over");
    };
    assert_eq!(
        (stands.text.as_str(), stands.versions.len()),
        (&*quicker, 2)
    );
    assert_eq!(stands.made, ["k-1".parse().unwrap()]);
    assert_eq!(checkout.shows("sorted", Some(1)).text, WRITTEN);
}

#[test]
fn a_new_pipeline_is_made_of_steps_where_no_file_has_its_name() {
    let checkout = Checkout::new();
    let steps = || DescriptionDraft::Steps {
        of: String::new(),
        title: "Only look".to_owned(),
        steps: vec![DescribedStep {
            name: "look".to_owned(),
            does: "answer".to_owned(),
            instructions: Some("Look.".to_owned()),
            ..DescribedStep::default()
        }],
    };
    let before = checkout.shows("only-look", None);
    assert_eq!((before.text.as_str(), before.digest), ("", None));
    let made = checkout.changes("k-1", "only-look", None, steps());
    assert!(made.news.unwrap().contains("only-look was made"));
    let shown = checkout.shows("only-look", None);
    let ReadDescription::Fits(plan) = shown.reads else {
        panic!("{:?}", shown.reads);
    };
    assert_eq!(plan.ways[0].ends, WayEnd::Answer);
    let taken = refusal(checkout.changes("k-2", "sorted", None, steps()));
    assert!(matches!(taken, DescriptionRefusal::Changed(_)));
    assert_eq!(checkout.says("sorted"), WRITTEN);
}

#[test]
fn nothing_is_written_that_no_run_could_follow() {
    let checkout = Checkout::new();
    let seen = checkout.shows("sorted", None).digest;
    let unknown = WRITTEN.replace("\"bug\", ", "");
    let refused = refusal(checkout.changes("k-1", "sorted", seen, text(&unknown)));
    assert!(matches!(refused, DescriptionRefusal::Unfit(_)));
    assert_eq!(checkout.says("sorted"), WRITTEN);
    let usual = refusal(checkout.changes("k-2", "feature", None, text(WRITTEN)));
    assert!(matches!(usual, DescriptionRefusal::Unfit(_)));
    assert!(!checkout.file("feature").exists());
}

#[cfg(unix)]
#[test]
fn nothing_is_written_through_a_link() {
    use std::os::unix::fs::symlink;

    let checkout = Checkout::new();
    let elsewhere = checkout.dir.path().join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    let linked = elsewhere.join("other.toml");
    fs::write(&linked, WRITTEN).unwrap();
    symlink(&linked, checkout.file("linked")).unwrap();
    let change = |name| refusal(checkout.changes("k-1", name, None, text(WRITTEN)));
    assert_eq!(change("linked"), DescriptionRefusal::Linked);
    let directory = checkout.file("new").parent().unwrap().to_owned();
    fs::remove_dir_all(&directory).unwrap();
    symlink(&elsewhere, &directory).unwrap();
    assert_eq!(change("new"), DescriptionRefusal::Linked);
    assert!(!elsewhere.join("new.toml").exists());
}

#[test]
fn a_draft_is_told_with_its_way_and_its_difference_and_nothing_is_written() {
    let checkout = Checkout::new();
    let outcome = |outcome: &str| StepOutcome::parse(outcome).unwrap();
    let supposed = |look: &str| SupposedOfRun {
        outcomes: BTreeMap::from([
            (named("look"), outcome(look)),
            // A step that the draft does not have.
            (named("gone"), outcome("bug")),
        ]),
        changed: None,
    };
    let renamed = WRITTEN.replace("\"none\"", "\"nothing\"");
    let looked = checkout.looks(text(&renamed), supposed("nothing"));
    let tried = looked.tried.unwrap();
    assert_eq!(tried.ends, Some(WayEnd::Answer));
    assert_eq!(tried.steps[1].passage, StepPassage::LeftOut);
    let of_look = Some(PassageBecause::Step(named("look")));
    assert_eq!(tried.steps[1].because, of_look);
    let fates: Vec<_> = looked.changes[0]
        .lines
        .iter()
        .map(|line| line.fate)
        .collect();
    assert!(fates.contains(&LineFate::Removed) && fates.contains(&LineFate::Added));

    let tried = checkout
        .looks(text(&renamed), supposed("none"))
        .tried
        .unwrap();
    assert_eq!(tried.steps[1].passage, StepPassage::NotKnown);
    // The usual pipeline can be tried too, and no draft makes another of it.
    let PipelinesAnswer::Looked(usual) = checkout
        .setups
        .pipelines(PipelinesWant::Look {
            name: named("feature"),
            draft: text("title ="),
            supposed: SupposedOfRun::default(),
        })
        .answer
    else {
        panic!("the usual pipeline is not told");
    };
    assert_eq!(usual.tried.unwrap().ends, Some(WayEnd::PullRequest));
    assert!(usual.changes.is_empty());
    let broken = checkout.looks(text("title ="), SupposedOfRun::default());
    assert!(matches!(broken.reads, ReadDescription::Unfit(_)));
    assert_eq!(checkout.says("sorted"), WRITTEN);
}
