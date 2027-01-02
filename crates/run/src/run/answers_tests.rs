//! The answers of a run's steps that no person was given to read.

use super::*;

/// A plan that nobody approves, and the work it is for.
fn an_unapproved_plan() -> Pipeline {
    pipeline(vec![
        ("plan", answers("Say how you will do it.")),
        ("build", work("Do it as the plan says.")),
        ("checks", required()),
    ])
}

fn after(pipeline: Pipeline, steps: Vec<Step>) -> Run {
    walk(begun(pipeline, limits(Duration::HOUR, 1, None)), steps)
}

/// What `run` hands over as answers that nobody read, once its agent goes on in a new session.
fn unread(run: &Run) -> Vec<(String, String)> {
    let mut run = run.clone();
    run.wish_is_done(GoesOnIn::NewSession);
    let answers = run.given().handing_over.unwrap().unread_answers;
    let told = |answer: &UnreadAnswer| (answer.step.as_str().to_owned(), answer.text.clone());
    answers.iter().map(told).collect()
}

#[test]
fn an_answer_nobody_reads_is_kept_until_a_later_one_of_its_step_takes_its_place_or_is_read() {
    let looked = || explained("In src.");
    let (look, plan) = (("look", "In src."), ("plan", PLAN));
    let other = "Skip them in the cache.";
    let again = || Step::Explained {
        text: other.to_owned(),
        outcome: None,
        said: Some(Box::new(said("w-2", "And the label."))),
    };
    for (run, kept) in [
        (after(a_plan_first(), vec![looked()]), vec![look]),
        (
            after(an_unapproved_plan(), vec![explained(PLAN)]),
            vec![plan],
        ),
        // They said something before they could read it, so it is worked on once more.
        (
            after(a_plan_first(), vec![looked(), explained_while_told()]),
            vec![look, plan],
        ),
        (
            after(
                a_plan_first(),
                vec![looked(), explained_while_told(), again()],
            ),
            vec![look, ("plan", other)],
        ),
        (
            after(
                a_plan_first(),
                vec![looked(), explained_while_told(), explained(other)],
            ),
            vec![look],
        ),
    ] {
        let kept: Vec<_> = kept
            .into_iter()
            .map(|(step, text)| (step.to_owned(), text.to_owned()))
            .collect();
        assert_eq!(unread(&run), kept, "{:?}", run.state());
    }
}
