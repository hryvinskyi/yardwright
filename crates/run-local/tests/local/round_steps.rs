//! A run that follows a pipeline of its own: several steps of work, commands that judge one of them,
//! no review.

use yw_domain::paths::PathGlob;
use yw_domain::run::pipeline::PipelineName;
use yw_run::output::OutputEnd;
use yw_run::{Does, Expect, Judges, PipelineStep, StepCommand};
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
    for (files, judges) in [
        ("web/**", &["required"][..]),
        ("*.rs", &["required", "style"]),
    ] {
        let mut factory = Factory::new(RIGHT, APPROVE, 0);
        let judged = Judged::by(&mut factory);
        let mut steps = judged.steps();
        steps.pop();
        let commands = vec![StepCommand {
            name: "style".to_owned(),
            command: judged.command("style"),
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
