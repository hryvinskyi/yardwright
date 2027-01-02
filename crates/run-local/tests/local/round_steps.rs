//! A run that follows a pipeline of its own: several steps of work, commands that judge one of them,
//! no review.

use yw_domain::paths::PathGlob;
use yw_domain::run::pipeline::PipelineName;
use yw_run::output::OutputEnd;
use yw_run::{Does, Expect, Failure, Judges, Money, PipelineStep, StepCommand};
use yw_run_local::Outputs;

use super::*;

pub(super) fn pipeline(steps: Vec<(&str, Does)>) -> Pipeline {
    let name = |name: &str| PipelineName::parse(name).unwrap();
    let steps = steps
        .into_iter()
        .map(|(step, does)| PipelineStep::new(name(step), does));
    Pipeline::new(
        name("own"),
        "An order of its own".to_owned(),
        steps.collect(),
    )
    .unwrap()
}

pub(super) fn work(instructions: &str) -> Does {
    Does::Work {
        instructions: Some(instructions.to_owned()),
    }
}

pub(super) fn required() -> Does {
    Does::Checks(Judges::Required)
}

/// One command of the step's own, called `name`.
fn own(name: &str, command: String, expect: Expect) -> Does {
    let commands = vec![StepCommand {
        name: name.to_owned(),
        command,
        on: None,
    }];
    Does::Checks(Judges::Own {
        commands,
        expect,
        when_changed: Vec::new(),
    })
}

/// A test first, which `command` has to see fail, then the work it is for.
fn a_test_first(command: String) -> Pipeline {
    pipeline(vec![
        ("reproduce", work("Write one test that fails.")),
        ("red", own("new test", command, Expect::Fail)),
        ("fix", work("Skip the refund.")),
        ("checks", required()),
        ("review", Does::Review),
    ])
}

/// How the runs of the step's own command `new test` are said to have ended, in their order.
fn new_test_ended(factory: &Factory) -> Vec<Option<OutputEnd>> {
    let outputs = Outputs::of(&factory.bench.dir.path().join("records"));
    let told = outputs.told(|_| false, None).unwrap();
    told.iter()
        .filter(|output| output.program.as_str() == "new test")
        .map(|output| output.end)
        .collect()
}

/// The step the run stands on.
fn stands_on(progress: &Progress) -> Option<&str> {
    progress.run.step_now().map(|step| step.name.as_str())
}

/// Judges that write down which commit they judged.
struct Judged(PathBuf);

impl Judged {
    /// Has the required checks of `factory` write that down too. Its run has a minute, so that one
    /// whose judges never let it go ends.
    fn by(factory: &mut Factory) -> Self {
        factory.settings.limits = Limits::new(time::Duration::MINUTE, 0, None).unwrap();
        let judged = Self(factory.bench.dir.path().join("judged"));
        factory.also_checks_by(&judged.command("required"));
        judged
    }

    fn command(&self, judge: &str) -> String {
        format!(
            "echo {judge} $(git rev-parse HEAD) >> '{}'",
            self.0.display()
        )
    }

    /// The steps of a run whose own command judges the work after the required checks.
    fn steps(&self) -> Vec<(&'static str, Does)> {
        vec![
            ("work", work("Skip the refund.")),
            ("checks", required()),
            ("style", own("style", self.command("style"), Expect::Pass)),
        ]
    }

    /// Every judge that ran, in order, and whether it judged the commit that is published.
    fn published(&self, factory: &Factory) -> Vec<(String, bool)> {
        let head = git(&factory.bench.remote, &["rev-parse", "alice/42-refund"]);
        read(&self.0)
            .lines()
            .map(|line| line.split_once(' ').unwrap())
            .map(|(judge, commit)| (judge.to_owned(), commit == head))
            .collect()
    }
}

fn told(judges: &[(&str, bool)]) -> Vec<(String, bool)> {
    let told = judges.iter();
    told.map(|(judge, published)| ((*judge).to_owned(), *published))
        .collect()
}

#[test]
fn work_nobody_reviews_is_published_once_each_judge_passed_it_and_its_text_says_so() {
    let mut factory = Factory::new(RIGHT, APPROVE, 0);
    let judged = Judged::by(&mut factory);
    let steps = pipeline(judged.steps());
    let progress = factory.go_on(factory.prepared(&steps), |_| {});
    assert_eq!(*progress.run.state(), published());
    assert_eq!(
        judged.published(&factory),
        told(&[("required", true), ("style", true)])
    );
    assert_eq!(factory.reviewer.calls(), 0);
    let body = factory.body().unwrap();
    assert!(body.contains("No independent review was made."), "{body}");
}

#[test]
fn a_commit_added_after_the_required_checks_is_published_only_once_every_judge_passed_it() {
    // Where the run stands when somebody adds the commit, whether a review follows, and the judges
    // that ran.
    for (stands, reviewed, judges) in [
        (
            Some("style"),
            true,
            vec![("required", false), ("required", true), ("style", true)],
        ),
        (
            None,
            false,
            vec![
                ("required", false),
                ("style", false),
                ("required", true),
                ("style", true),
            ],
        ),
    ] {
        let mut factory = Factory::new(RIGHT, APPROVE, 0);
        let judged = Judged::by(&mut factory);
        let mut steps = judged.steps();
        if reviewed {
            steps.push(("review", Does::Review));
        }
        let mut intervened = false;
        let progress = factory.go_on(factory.prepared(&pipeline(steps)), |progress| {
            if progress.run.goes_on() && stands_on(progress) == stands && !intervened {
                intervened = true;
                factory.somebody_commits();
            }
        });
        assert_eq!(*progress.run.state(), published());
        assert_eq!(judged.published(&factory), told(&judges));
        assert_eq!(factory.reviewer.calls(), u32::from(reviewed));
        if reviewed {
            assert!(factory.reviewer.prompt(1).contains("fn extra()"));
        }
    }
}

#[test]
fn a_command_that_had_to_fail_and_passed_sends_the_work_back_and_leads_to_the_next_step_once_it_fails()
 {
    let factory = Factory::new(
        "1) echo 'Looked at it.' ;;\n\
         2) echo 'fn skips_zero() {}' > new_test.rs; echo 'Wrote the test.' ;;\n\
         *) echo 'fn refund() { skip_zero() }' > refund.rs; echo 'Skipped refunds of zero.' ;;",
        APPROVE,
        1,
    );
    let steps = a_test_first("test ! -e new_test.rs".to_owned());
    let progress = factory.go_on(factory.prepared(&steps), |_| {});
    assert_eq!(*progress.run.state(), published());
    assert_eq!((factory.implementer.calls(), progress.run.fixes()), (3, 1));
    let agent = |call| factory.implementer.prompt(call);
    assert!(
        agent(1).contains(
            "- `grep -q skip_zero refund.rs`\n- `cargo fmt`\n- `test ! -e new_test.rs`\n"
        ),
        "{}",
        agent(1)
    );
    assert!(agent(2).contains("had to fail"), "{}", agent(2));
    assert!(agent(2).contains("## new test"), "{}", agent(2));
    assert!(agent(3).contains("Skip the refund."), "{}", agent(3));
    assert_eq!(
        new_test_ended(&factory),
        [OutputEnd::UnexpectedPass, OutputEnd::ExpectedFailure].map(Some)
    );
}

#[test]
fn a_command_that_is_not_there_confirms_no_failure_and_runs_again_once_a_person_says_so() {
    let factory = Factory::new(RIGHT, APPROVE, 0);
    let script = factory.bench.dir.path().join("new-test.sh");
    let steps = a_test_first(format!("sh -c '{}'", script.display()));
    let mut held_up = factory.go_on(factory.prepared(&steps), |_| {});
    let why = held_up.run.held_up().unwrap();
    assert!(why.contains("'new test'") && why.contains("127"), "{why}");
    assert_eq!(stands_on(&held_up), Some("red"));
    assert_eq!(factory.implementer.calls(), 1);

    fs::write(&script, "#!/bin/sh\nexit 1\n").unwrap();
    make_executable(&script);
    held_up.run.go_on();
    let progress = factory.go_on(held_up, |_| {});
    assert_eq!(*progress.run.state(), published());
    assert_eq!((factory.implementer.calls(), progress.run.fixes()), (2, 0));
    assert_eq!(
        new_test_ended(&factory),
        [OutputEnd::Disturbed, OutputEnd::ExpectedFailure].map(Some)
    );
}

#[test]
fn commands_for_files_that_the_work_left_alone_do_not_run() {
    let a_page = RIGHT.replacen("*)", "*) mkdir 'the  web'; echo > 'the  web/page';", 1);
    for (work, files, judges) in [
        (RIGHT, "web/**", &["required"][..]),
        (RIGHT, "*.rs", &["required", "style"]),
        (&a_page, "the  web/**", &["required", "style"]),
    ] {
        let mut factory = Factory::new(work, APPROVE, 0);
        let judged = Judged::by(&mut factory);
        let mut steps = judged.steps();
        steps.pop();
        let commands = vec![StepCommand {
            name: "style".to_owned(),
            command: judged.command("style"),
            on: None,
        }];
        let style = Does::Checks(Judges::Own {
            commands,
            expect: Expect::Pass,
            when_changed: vec![PathGlob::parse(files).unwrap()],
        });
        steps.push(("style", style));
        let progress = factory.go_on(factory.prepared(&pipeline(steps)), |_| {});
        assert_eq!(*progress.run.state(), published(), "{files}");
        let judges: Vec<_> = judges.iter().map(|judge| (*judge, true)).collect();
        assert_eq!(judged.published(&factory), told(&judges), "{files}");
    }
}

#[test]
fn each_step_of_work_is_a_commit_of_the_work_by_one_session_and_all_of_it_is_reviewed_once() {
    let pipeline = pipeline(vec![
        ("skip", work("Skip the refund.")),
        ("skipped", required()),
        ("keep", work("Keep the button.")),
        ("kept", required()),
        ("review", Does::Review),
    ]);

    let factory = Factory::new(RIGHT_THEN_THE_BUTTON, APPROVE, 0);
    let progress = factory.go_on(factory.prepared(&pipeline), |_| {});
    assert_eq!(*progress.run.state(), published());
    let (implementer, reviewer) = (&factory.implementer, &factory.reviewer);
    assert_eq!((implementer.calls(), reviewer.calls()), (2, 1));
    assert_eq!(implementer.session(2), "s-1");
    assert!(implementer.prompt(1).contains("Skip the refund."));
    assert!(implementer.prompt(2).contains("Keep the button."));
    let work = progress.run.workplace().unwrap();
    let commits = format!("{}..alice/42-refund", work.base);
    assert_eq!(
        git(&factory.bench.remote, &["log", "--format=%s", &commits]),
        "Work item 42\nWork item 42"
    );
}

/// Steps of a run whose `style`, which `command` is, judges the work at the same time as `last`.
fn with_style_beside(command: String, last: (&str, Does)) -> Pipeline {
    all_beside(vec![("style", own("style", command, Expect::Pass)), last])
}

/// Steps of a run in which all the `judges` judge the work at the same time.
fn all_beside(judges: Vec<(&str, Does)>) -> Pipeline {
    let name = |name: &str| PipelineName::parse(name).unwrap();
    let first = [("work", work("Skip the refund.")), ("checks", required())];
    let alone = first.len() + 1;
    let steps = first.into_iter().chain(judges).enumerate();
    let steps = steps.map(|(place, (step, does))| PipelineStep {
        beside: place >= alone,
        ..PipelineStep::new(name(step), does)
    });
    Pipeline::new(name("own"), "At the same time".to_owned(), steps.collect()).unwrap()
}

/// What a program does that says it is there as `own` and waits until the `other` is there too.
fn meets(at: &Path, own: &str, other: &str) -> String {
    format!(
        "touch '{0}/{own}'; until test -e '{0}/{other}'; do sleep 0.05; done",
        at.display()
    )
}

#[test]
fn steps_beside_each_other_judge_at_the_same_time_and_the_agent_is_told_of_both_at_once() {
    let place = tempfile::tempdir().unwrap();
    let at = place.path();
    let review = meets(at, "review", "style");
    let mut factory = Factory::new(RIGHT, &format!("1) {review}; {REVISE}\n{APPROVE}"), 1);
    factory.settings.limits = Limits::new(time::Duration::MINUTE, 1, None).unwrap();
    let fails_once = format!(
        "{}; test -e '{1}/again' || {{ touch '{1}/again'; echo 'two spaces'; exit 1; }}",
        meets(at, "style", "review"),
        at.display()
    );
    let steps = with_style_beside(fails_once, ("review", Does::Review));
    let progress = factory.go_on(factory.prepared(&steps), |_| {});
    assert_eq!(*progress.run.state(), published());
    assert_eq!((factory.reviewer.calls(), progress.run.fixes()), (2, 1));
    let told = factory.implementer.prompt(2);
    for part in ["name the rule", "## style", "two spaces"] {
        assert!(told.contains(part), "{part}: {told}");
    }

    let mut factory = Factory::new(RIGHT, APPROVE, 0);
    factory.settings.limits = Limits::new(time::Duration::MINUTE, 0, None).unwrap();
    let links = own("links", meets(at, "links", "spelling"), Expect::Pass);
    let steps = with_style_beside(meets(at, "spelling", "links"), ("links", links));
    let progress = factory.go_on(factory.prepared(&steps), |_| {});
    assert_eq!(*progress.run.state(), published());
}

#[test]
fn a_review_is_not_paid_for_again_when_a_command_beside_it_could_not_judge() {
    let mut factory = Factory::new(RIGHT, APPROVE, 0);
    // The work and its review take all of it.
    let budget = Money::from_micros(2000);
    factory.settings.limits = Limits::new(time::Duration::HOUR, 0, Some(budget)).unwrap();
    let free = factory.bench.dir.path().join("free");
    let steps = with_style_beside(
        format!("test -e '{}' || exit 75", free.display()),
        ("review", Does::Review),
    );
    let mut held_up = factory.go_on(factory.prepared(&steps), |_| {});
    let why = held_up.run.held_up().unwrap();
    assert!(why.contains("'style'"), "{why}");
    assert_eq!(stands_on(&held_up), Some("review"));

    fs::write(&free, "").unwrap();
    held_up.run.go_on();
    let progress = factory.go_on(held_up, |_| {});
    assert_eq!(*progress.run.state(), published());
    assert_eq!(factory.reviewer.calls(), 1);
}

#[test]
fn commands_that_judged_the_work_do_not_run_again_when_those_beside_them_could_not() {
    let factory = Factory::new(RIGHT, APPROVE, 0);
    let (free, runs) = (
        factory.bench.dir.path().join("free"),
        factory.bench.dir.path().join("links"),
    );
    let links = own(
        "links",
        format!("echo run >> '{}'", runs.display()),
        Expect::Pass,
    );
    let steps = with_style_beside(
        format!("test -e '{}' || exit 75", free.display()),
        ("links", links),
    );
    let mut held_up = factory.go_on(factory.prepared(&steps), |_| {});
    assert!(held_up.run.held_up().is_some());

    fs::write(&free, "").unwrap();
    held_up.run.go_on();
    let progress = factory.go_on(held_up, |_| {});
    assert_eq!(*progress.run.state(), published());
    assert_eq!(read(&runs), "run\n");
}

#[test]
fn what_a_kept_command_found_is_told_to_the_agent_once() {
    let factory = Factory::new(RIGHT, APPROVE, 1);
    let place = tempfile::tempdir().unwrap();
    let (free, tried) = (place.path().join("free"), place.path().join("tried"));
    let links = own(
        "links",
        format!(
            "test -e '{0}' || {{ touch '{0}'; echo a dead link; exit 1; }}",
            tried.display()
        ),
        Expect::Pass,
    );
    let steps = with_style_beside(
        format!("test -e '{}' || exit 75", free.display()),
        ("links", links),
    );
    let mut held_up = factory.go_on(factory.prepared(&steps), |_| {});
    assert!(held_up.run.held_up().is_some());

    fs::write(&free, "").unwrap();
    held_up.run.go_on();
    let progress = factory.go_on(held_up, |_| {});
    assert_eq!(*progress.run.state(), published());
    let told = factory.implementer.prompt(2);
    assert_eq!(told.matches("a dead link").count(), 1, "{told}");
}

#[test]
fn a_changed_tree_ends_the_run_also_when_a_command_beside_could_not_judge() {
    let factory = Factory::new(RIGHT, APPROVE, 0);
    let tried = factory.bench.dir.path().join("tried");
    let tried = tried.display();
    let steps = all_beside(vec![
        (
            "style",
            own("style", format!("touch '{tried}'; exit 75"), Expect::Pass),
        ),
        (
            "spoils",
            own(
                "spoils",
                format!(
                    "until test -e '{tried}'; do sleep 0.05; done; sleep 1; echo '//' >> refund.rs"
                ),
                Expect::Pass,
            ),
        ),
        ("review", Does::Review),
    ]);
    let progress = factory.go_on(factory.prepared(&steps), |_| {});
    assert!(
        matches!(progress.run.failure(), Some(Failure::WorkChanged(_))),
        "{:?}",
        progress.run.state()
    );
}

#[test]
fn a_review_done_before_the_commands_beside_it_is_kept_should_the_machine_go_down_meanwhile() {
    let place = tempfile::tempdir().unwrap();
    let free = place.path().join("free");
    let mut factory = Factory::new(RIGHT, APPROVE, 0);
    factory.settings.limits = Limits::new(time::Duration::MINUTE, 0, None).unwrap();
    let steps = with_style_beside(
        format!("until test -e '{}'; do sleep 0.05; done", free.display()),
        ("review", Does::Review),
    );
    let mut left = None;
    let whole = factory.go_on(factory.prepared(&steps), |saved| {
        if factory.reviewer.calls() == 1 && left.is_none() {
            left = Some(saved.clone());
            fs::write(&free, "").unwrap();
        }
    });
    assert_eq!(*whole.run.state(), published());

    let left = left.unwrap();
    assert_eq!(stands_on(&left), Some("review"));
    assert_eq!(
        left.run.spent().known_cost(),
        whole.run.spent().known_cost()
    );
    let progress = factory.go_on(left, |_| {});
    assert_eq!(*progress.run.state(), published());
    assert_eq!(factory.reviewer.calls(), 1);
    assert_eq!(progress.reviews, 1);
}
