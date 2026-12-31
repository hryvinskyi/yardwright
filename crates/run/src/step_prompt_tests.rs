//! What the implementer of a run that follows a pipeline is told of the step it is in.

use super::*;

const REPRODUCE: &str = "Write one test that fails.";
const FIX: &str = "Mend it so that the test passes.";
const TOLD: &str = "Keep the old button.";
const ANSWER: &str = "No fee: skip it.";

/// What the implementer of `run` is told for the work the run is at.
fn told_to_work(run: &Run) -> String {
    let State::Implementing(assignment) = *run.state() else {
        panic!("{:?}", run.state());
    };
    implementer_prompt(&item(), assignment, &[], run.given())
}

/// What a command called `name` printed, and whether it ended as it had to.
fn printed(name: &str, passed: bool) -> Step {
    let check = Check {
        name: name.to_owned(),
        expect: Expect::Pass,
        passed,
        output: format!("the end of {name}"),
        whole: None,
        by: None,
    };
    Step::Checked(Checks::new(vec![check]).unwrap())
}

#[test]
fn an_agent_has_the_instructions_of_its_step_with_any_work_and_a_persons_words_count_for_more() {
    let then = |steps: Vec<Step>, more: Vec<Step>| [steps, more].concat();
    // The steps to some work, what the step of that work asks for, and what a person said by then
    // beside the words they say now.
    for (steps, asks, other, answered) in [
        (vec![prepared()], REPRODUCE, FIX, None),
        (to_the_fix(), FIX, REPRODUCE, None),
        (then(to_the_fix(), vec![Step::CutOff]), FIX, REPRODUCE, None),
        (then(to_red(), vec![failed()]), REPRODUCE, FIX, None),
        (
            then(to_the_review(), vec![sent_back()]),
            FIX,
            REPRODUCE,
            None,
        ),
        (then(to_the_forge(), vec![failed()]), FIX, REPRODUCE, None),
        (
            then(to_the_fix(), vec![asked(), answered()]),
            FIX,
            REPRODUCE,
            Some(ANSWER),
        ),
        (to_red(), REPRODUCE, FIX, None),
    ] {
        let run = walk(following(1, steps), [told()]);
        let prompt = told_to_work(&run);
        assert_eq!(prompt.matches(asks).count(), 1, "{prompt}");
        assert!(!prompt.contains(other), "{prompt}");
        for words in [Some(TOLD), answered].into_iter().flatten() {
            let after = prompt.split_once(asks).unwrap().1;
            assert_eq!(after.matches(words).count(), 1, "{prompt}");
        }
        assert!(prompt.contains("their words count"), "{prompt}");
        for whole in ["so that the work item is done", "Go on with the work item"] {
            assert!(!prompt.contains(whole), "{prompt}");
        }
    }
}

#[test]
fn an_agent_is_told_which_commands_had_to_fail_by_the_step_that_judged_and_not_to_make_them_pass() {
    // Two steps run a command of one name, and only the second of them expects it to fail.
    let judged_twice = pipeline(vec![
        ("work", work("Do it.")),
        ("checks", required()),
        ("green", own("new-test", Expect::Pass)),
        ("red", own("new-test", Expect::Fail)),
    ]);
    let (has_to_pass, had_to_fail) = ("Fix the work so that they pass", "had to fail");
    for (passed, says, never) in [
        (0, has_to_pass, had_to_fail),
        (1, has_to_pass, had_to_fail),
        (2, had_to_fail, has_to_pass),
    ] {
        let judges = vec![printed("new-test", true); passed];
        let run = new_run(limits(Duration::HOUR, 1, None)).following(judged_twice.clone());
        let run = walk(run, [prepared(), Step::Implemented]);
        let run = walk(walk(run, judges), [printed("new-test", false)]);
        let kept = serde_json::to_string(&run).unwrap();
        for run in [run, serde_json::from_str(&kept).unwrap()] {
            let prompt = told_to_work(&run);
            assert!(prompt.contains(says), "{prompt}");
            assert!(!prompt.contains(never), "{prompt}");
            assert!(prompt.contains("## new-test\n\n```\nthe end of new-test\n```"));
        }
    }
}

#[test]
fn an_agent_hears_of_a_review_only_where_another_agent_makes_one() {
    let begun = |pipeline: &Pipeline| {
        let run = new_run(limits(Duration::HOUR, 1, None)).following(pipeline.clone());
        told_to_work(&walk(run, [prepared()]))
    };
    let reviewed =
        "runs the project's checks on it, has another agent review it, and opens the pull request.";
    let not_reviewed = "runs the project's checks on it, and opens the pull request.";
    for (pipeline, says) in [
        (Pipeline::feature(), reviewed),
        (&unreviewed(), not_reviewed),
    ] {
        let prompt = begun(pipeline);
        assert!(prompt.contains(says), "{prompt}");
    }
}
