//! A run with a step whose agent reads the tree and answers in words.

use yw_run::{Assignment, Does, StepAnswer};

use super::round_steps::{pipeline, required, work};
use super::*;

const PLAN: &str = "Skip refunds of zero in refund.rs.";
const RULE: &str = "Only refunds of exactly zero.";

/// The branch of a script that closes the turn with `summary` and nothing else.
pub(super) fn says(summary: &str) -> String {
    format!(
        r#"printf '%s\n' '{{"title":"T","why":"W","changes":["C"],"summary":"{summary}","assumptions":[],"questions":[],"reply":"No network."}}'"#
    )
}

pub(super) fn answers(instructions: &str) -> Does {
    Does::Answer {
        instructions: instructions.to_owned(),
        outcomes: Vec::new(),
    }
}

/// An answer and nothing after it.
fn research() -> Pipeline {
    pipeline(vec![("research", answers("Say why refunds are slow."))])
}

/// The texts of the answers a person reads.
fn texts(progress: &Progress) -> Vec<&str> {
    let answers = progress.run.step_answers().iter();
    answers
        .map(|answer: &StepAnswer| answer.text.as_str())
        .collect()
}

/// The commit the tree of the run is at, and what git sees changed in it.
fn tree_of(factory: &Factory) -> (String, String) {
    let tree = factory.tree();
    (
        git(&tree, &["rev-parse", "HEAD"]),
        git(&tree, &["status", "--porcelain"]),
    )
}

#[test]
fn an_answer_is_read_from_an_agent_that_only_reads_and_tells_nothing_of_a_change() {
    let said = says("It is in /home/alice/refund.rs.").replace(
        r#""assumptions":[]"#,
        &format!(r#""assumptions":["{RULE}"]"#),
    );
    let mut factory = Factory::new(&format!("*) {said} ;;"), APPROVE, 0);
    // Nothing is changed in this step, so nobody asks whether yw's hooks ran.
    factory.hooks = false;
    factory.implementer.sizes = vec![(Some(40), 1)];
    let progress = factory.go_on(factory.prepared(&research()), |_| {});
    assert_eq!(*progress.run.state(), State::Answered);
    assert_eq!(size(&progress), (Some(40), 1));
    assert_eq!(factory.implementer.work(1), "answer");
    assert_eq!(
        texts(&progress),
        [format!(
            "It is in refund.rs.\n\n## Choices the item left open\n\n- {RULE}"
        )]
    );
    let base = progress.run.workplace().unwrap().base.to_string();
    assert_eq!(tree_of(&factory), (base, String::new()));
    let told_of_it = Progress {
        reply: "No network.".to_owned(),
        replies: 1,
        session: progress.session.clone(),
        sessions: progress.sessions.clone(),
        ..Progress::of(progress.run.clone())
    };
    assert_eq!(progress, told_of_it);
    assert!(progress.session.is_some());
}

#[test]
fn an_answer_names_a_file_that_yw_gave_its_agent_by_itself_however_the_way_to_it_is_spelled() {
    let mut factory = Factory::new("", APPROVE, 0);
    let machine = factory.bench.dir.path().canonicalize().unwrap();
    let records = factory.bench.dir.path().join("records");
    // yw keeps the copies beside the records of the run, here behind a link and not in the home
    // directory.
    let configured = factory.bench.dir.path().join("item-files");
    let resolved = machine.join("elsewhere");
    fs::create_dir(&resolved).unwrap();
    std::os::unix::fs::symlink(&resolved, &configured).unwrap();
    let pictures = factory.bench.dir.path().join("word-pictures");
    let said = says(&format!(
        "Asked in {}/3-steps.txt, which is {}/3-steps.txt, by {}/settings.json, as {}/p-1.png shows.",
        resolved.display(),
        configured.display(),
        records.display(),
        pictures.display()
    ));
    let log = factory.implementer.log.clone();
    factory.implementer = Scripted::new(log, &format!("*) {said} ;;"));
    let progress = factory.go_on(factory.prepared(&research()), |_| {});
    assert_eq!(
        texts(&progress),
        ["Asked in 3-steps.txt, which is 3-steps.txt, by settings.json, as p-1.png shows."]
    );
}

#[test]
fn a_question_names_no_directory_of_the_machine_and_one_that_says_nothing_then_is_asked_for_again()
{
    for pipeline in [Pipeline::feature(), &research()] {
        let mut factory = Factory::new("", APPROVE, 0);
        let files = factory.bench.dir.path().join("item-files");
        let (files, tree) = (files.display(), factory.tree());
        let asks = |question: &str, choice: &str| {
            format!(
                r#"echo '{{"summary":"","assumptions":[],"questions":[{{"question":"{question}","choices":["{choice}","None"]}}]}}'"#
            )
        };
        let nothing = asks(&format!("{files}/"), "Yes");
        let question = format!("Is {files}/3-steps.txt right?");
        let choice = format!("Keep {}/refund.rs", tree.display());
        let cases = format!("1) {nothing} ;;\n*) {} ;;", asks(&question, &choice));
        let log = factory.implementer.log.clone();
        factory.implementer = Scripted::new(log, &cases);
        let progress = factory.go_on(factory.prepared(pipeline), |_| {});
        let State::WaitingForAnswer(asked) = progress.run.state() else {
            panic!("{:?}", progress.run.state())
        };
        assert_eq!(
            asked.to_string(),
            "1. Is 3-steps.txt right?\n   a) Keep refund.rs\n   b) None\n"
        );
        assert_eq!(factory.implementer.calls(), 2);
    }
}

#[test]
fn an_approved_plan_is_worked_on_in_its_session_with_all_a_first_work_gets_and_its_reviewer_reads_it()
 {
    let mut factory = Factory::new(&format!("1) {} ;;\n{RIGHT}", says(PLAN)), APPROVE, 0);
    factory.settings.pull_request.template = true;
    let remote = &factory.bench.remote;
    fs::write(remote.join("pull_request_template.md"), "## Story\n").unwrap();
    git(remote, &["add", "."]);
    git(remote, &["commit", "-q", "-m", "A template"]);
    let steps = pipeline(vec![
        ("plan", answers("Say how.")),
        ("agreed", Does::Approval),
        ("build", work("Do it as the plan says.")),
        ("checks", required()),
        ("review", Does::Review),
    ]);
    let mut progress = factory.go_on(factory.prepared(&steps), |_| {});
    assert!(progress.run.waits_for_approval(), "{progress:?}");
    assert_eq!(progress.by_template, None);
    progress.run = progress
        .run
        .after(Step::Answered("Approve".to_owned()), Spent::default())
        .unwrap();

    let progress = factory.go_on(progress, |_| {});
    assert_eq!(*progress.run.state(), published());
    assert_eq!(progress.by_template, Some(true));
    let agent = &factory.implementer;
    assert_eq!(
        (
            agent.calls(),
            agent.work(1),
            agent.work(2),
            agent.session(2)
        ),
        (
            2,
            "answer".to_owned(),
            "implement".to_owned(),
            "s-1".to_owned()
        )
    );
    for of_work in ["## Story", "- `cargo fmt`"] {
        assert!(!agent.prompt(1).contains(of_work), "{}", agent.prompt(1));
        assert!(agent.prompt(2).contains(of_work), "{}", agent.prompt(2));
    }
    assert!(factory.reviewer.prompt(1).contains(PLAN));
}

/// The branch of a script that closes its turn with `summary` and says that it came to `outcome`.
fn comes_to(outcome: &str, summary: &str) -> String {
    let outcome = format!(r#""outcome":"{outcome}","questions""#);
    says(summary).replace(r#""questions""#, &outcome)
}

/// What is a bug is mended, and what is a question is answered.
fn sorted() -> Pipeline {
    serde_json::from_value(serde_json::json!({
        "name": "sorted", "title": "Sorted first",
        "steps": [
            {
                "name": "triage", "does": "answer", "instructions": "Say what it is.",
                "outcomes": ["bug", "question"],
            },
            {
                "name": "reply", "does": "answer", "instructions": "Say why.",
                "when": {"triage": ["question"]},
            },
            {"name": "fix", "does": "work", "when": {"triage": ["bug"]}},
            {"name": "checks", "does": "checks", "when": {"triage": ["bug"]}},
        ],
    }))
    .unwrap()
}

#[test]
fn what_an_agent_says_its_answer_came_to_leads_the_run_and_a_word_the_step_does_not_name_is_asked_for_again()
 {
    let bug = format!(
        "1) {} ;;\n2) {} ;;\n{RIGHT}",
        comes_to("feature", "It is new."),
        comes_to("bug", "Zero is charged.")
    );
    let factory = Factory::new(&bug, APPROVE, 0);
    let progress = factory.go_on(factory.prepared(&sorted()), |_| {});
    assert_eq!(*progress.run.state(), published());
    let agent = &factory.implementer;
    let works: Vec<String> = (1..=agent.calls()).map(|call| agent.work(call)).collect();
    assert_eq!(works, ["answer", "answer", "implement"]);
    assert!(
        agent.prompt(2).contains("`bug`, `question`"),
        "{}",
        agent.prompt(2)
    );

    let question = format!(
        "1) {} ;;\n*) {} ;;",
        comes_to("question", "They ask why."),
        says("It is meant so.")
    );
    let factory = Factory::new(&question, APPROVE, 0);
    let progress = factory.go_on(factory.prepared(&sorted()), |_| {});
    assert_eq!(*progress.run.state(), State::Answered);
    assert_eq!(texts(&progress), ["It is meant so."]);
    assert_eq!(factory.implementer.calls(), 2);
}

#[test]
fn an_agent_that_changes_the_tree_while_it_only_answers_ends_the_run_and_its_change_is_undone() {
    let edits = "echo '// planned' >> refund.rs; touch planted.rs";
    let answers_after = says(PLAN);
    let commits = "git add . && git -c core.hooksPath=/dev/null commit -q -m 'Begin'";
    for script in [
        format!("{edits}; {answers_after}"),
        format!("{edits}; {commits}; {answers_after}"),
        format!("{edits}; echo '{BROKE_OFF}'"),
        format!(r#"{edits}; echo '{{"summary":"","assumptions":[],"questions":["Which fee?"]}}'"#),
    ] {
        let factory = Factory::new(&format!("*) {script} ;;"), APPROVE, 1);
        let progress = factory.go_on(factory.prepared(&research()), |_| {});
        let State::Failed(Failure::Broken(why)) = progress.run.state() else {
            panic!("{script}: {:?}", progress.run.state())
        };
        assert!(why.contains("'research'"), "{why}");
        assert!(why.contains("only answers"), "{why}");
        let base = progress.run.workplace().unwrap().base.to_string();
        assert_eq!(tree_of(&factory), (base, String::new()), "{script}");
        assert_eq!((texts(&progress), factory.implementer.calls()), (vec![], 1));
    }
}

/// A run at its last answer, whose person says something while the agent is at it.
fn told_meanwhile(factory: &Factory) -> Progress {
    told_meanwhile_with(factory, WordPictures::default())
}

/// The same with `pictures` beside the words.
fn told_meanwhile_with(factory: &Factory, pictures: WordPictures) -> Progress {
    let at_work = State::Implementing(Assignment::Item);
    factory.desk.says_with(at_work, "Name the files.", pictures);
    factory.prepared(&research())
}

#[test]
fn what_a_person_says_during_the_last_answer_is_answered_too_and_let_go_of_once_it_is_saved() {
    let factory = Factory::new(
        &format!(
            "1) {} ;;\n*) {} ;;",
            says("Slow."),
            says("Slow in refund.rs.")
        ),
        APPROVE,
        0,
    );
    let key = SendingKey::parse("w-1").unwrap();
    let (pictures, copy) = factory.copied_picture();
    let mut saved = 0;
    let progress = factory.go_on(told_meanwhile_with(&factory, pictures), |progress| {
        if progress.run.knows(&key) && saved == 0 {
            saved += 1;
            // The desk loses the first word it gets of what is written down.
            assert!(!factory.desk.lost.get(), "let go of before it was saved");
        }
    });
    assert_eq!((progress.run.state(), saved), (&State::Answered, 1));
    assert_eq!(factory.implementer.calls(), 2);
    let again = factory.implementer.prompt(2);
    assert_eq!(again.matches("Name the files.").count(), 1, "{again}");
    assert!(again.contains(&*copy.to_string_lossy()), "{again}");
    let folder = copy.parent().unwrap().to_string_lossy();
    assert_eq!(factory.implementer.readable(2), folder);
    assert_eq!(texts(&progress), ["Slow in refund.rs."]);
    assert!(factory.desk.waits.borrow().is_none());
}

#[test]
fn what_a_person_says_during_the_last_answer_is_answered_too_under_a_token_limit_that_is_far() {
    let mut factory = Factory::new(&format!("*) {} ;;", says("Slow.")), APPROVE, 0);
    factory.implementer.tokens = Some(10);
    let limits = factory.settings.limits.with_tokens(Some(1000));
    factory.settings.limits = limits.unwrap();
    let progress = factory.go_on(told_meanwhile(&factory), |_| {});
    assert_eq!(*progress.run.state(), State::Answered);
    assert_eq!(factory.implementer.calls(), 2);
    let again = factory.implementer.prompt(2);
    assert!(again.contains("Name the files."), "{again}");
}

#[test]
fn what_a_person_says_during_the_last_answer_waits_when_no_agent_may_start_and_the_answer_stands() {
    let mut factory = Factory::new(&format!("*) {} ;;", says("Slow.")), APPROVE, 0);
    factory.settings.limits =
        Limits::new(time::Duration::hours(1), 0, Some(Money::from_micros(1000))).unwrap();
    let progress = factory.go_on(told_meanwhile(&factory), |_| {});
    assert_eq!(*progress.run.state(), State::Answered);
    assert_eq!(factory.implementer.calls(), 1);
    assert_eq!(texts(&progress), ["Slow."]);
    assert_eq!(progress.run.told(), []);
    assert!(factory.desk.waits.borrow().is_some());
}

#[test]
fn a_run_stopped_while_it_leaves_an_answer_leaves_what_was_said_where_it_waits() {
    let mut factory = Factory::new(&format!("*) {} ;;", says("Slow.")), APPROVE, 0);
    factory.stops_when_asked = true;
    let progress = factory.go_on(told_meanwhile(&factory), |_| {});
    assert_eq!(*progress.run.state(), State::Stopped);
    assert_eq!(progress.run.told(), []);
    assert!(factory.desk.waits.borrow().is_some() && !factory.desk.lost.get());
}

#[test]
fn an_agent_that_asks_before_it_answers_goes_on_with_its_answer_in_the_same_step() {
    let asks = r#"echo '{"summary":"","assumptions":[],"questions":["Which fee?"]}'"#;
    let factory = Factory::new(
        &format!("1) {asks} ;;\n*) {} ;;", says("Slow.")),
        APPROVE,
        0,
    );
    let mut progress = factory.go_on(factory.prepared(&research()), |_| {});
    assert!(matches!(progress.run.state(), State::WaitingForAnswer(_)));
    progress.run = progress
        .run
        .after(Step::Answered("The card's.".to_owned()), Spent::default())
        .unwrap();
    let progress = factory.go_on(progress, |_| {});
    assert_eq!(*progress.run.state(), State::Answered);
    let agent = &factory.implementer;
    assert_eq!(
        (agent.work(2), agent.session(2)),
        ("answer".into(), "s-1".into())
    );
    assert!(agent.prompt(2).contains("The card's."));
}

#[test]
fn an_answer_that_says_nothing_once_it_is_cleaned_is_asked_for_again() {
    let factory = Factory::new(
        &format!("1) {} ;;\n*) {} ;;", says(r"\u0007 \u0000"), says("Slow.")),
        APPROVE,
        0,
    );
    let progress = factory.go_on(factory.prepared(&research()), |_| {});
    assert_eq!(*progress.run.state(), State::Answered);
    assert_eq!(factory.implementer.calls(), 2);
    assert_eq!(texts(&progress), ["Slow."]);
    let again = factory.implementer.prompt(2);
    assert!(again.contains("ended without"), "{again}");
    assert!(!again.contains("What you changed"), "{again}");
}
