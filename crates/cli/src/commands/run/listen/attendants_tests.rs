use yw_run::{Questions, Step};

use super::*;
use crate::commands::run::sample::{self, record};

fn answered() -> Step {
    Step::Answered("Zero.".to_owned())
}

/// A run that has asked `turns` times, the last question with its answer still to come.
fn asking(turns: u32, told: bool) -> Record {
    let question = || Questions::new(vec!["Which rate?".to_owned()]).unwrap();
    let mut steps = vec![Step::Asked(question())];
    for _ in 1..turns {
        steps.extend([answered(), Step::Asked(question())]);
    }
    let mut record = record(steps, true);
    record.told = told;
    record
}

fn after(step: Step) -> Record {
    record(
        vec![
            Step::Asked(Questions::new(vec!["Which rate?".to_owned()]).unwrap()),
            answered(),
            step,
        ],
        true,
    )
}

#[test]
fn a_run_that_the_answer_ended_is_told_to_be_over_and_not_to_go_on() {
    let told = |now: &Record| became(Aim::Answer, 1, now);
    assert_eq!(told(&asking(1, true)), None);
    assert_eq!(told(&after(Step::Implemented)), Some(News::GoesOn));
    assert_eq!(told(&asking(2, false)), Some(News::GoesOn));
    let stopped = Some(News::Over("stopped".to_owned()));
    assert_eq!(told(&after(Step::Stopped)), stopped);
    // Whether its item is handed over, the end of its process shows.
    assert_eq!(told(&sample::answered(false)), None);
}

#[test]
fn a_failure_of_a_run_that_answered_and_keeps_its_item_is_told_apart_since_nothing_tries_it_again()
{
    let dir = tempfile::tempdir().unwrap();
    let mut attendants = Attendants::new(dir.path().to_owned());
    let run = RunKey::parse("r-0123456789ab").unwrap();
    let why = || "The server does not answer.".to_owned();
    let failed = || Some(News::Failed(Aim::Answer, why()));
    let kept = || Some(News::KeepsItem(why()));
    // The server is away for the answer and then for the item, which is told in the same words.
    for (now, told) in [
        (None, failed()),
        (Some(asking(1, true)), None),
        (Some(sample::answered(false)), kept()),
        (Some(sample::answered(false)), None),
    ] {
        let news = attendants.failed(&run, Aim::Answer, 1, why(), now.as_ref());
        assert_eq!(news, told);
    }
}

#[test]
fn a_question_is_told_to_be_on_its_item_once_it_is() {
    let asked = |now: &Record| became(Aim::Ask, 1, now);
    assert_eq!(asked(&asking(1, false)), None);
    assert_eq!(asked(&asking(1, true)), Some(News::Asked));
    assert_eq!(asked(&after(Step::Implemented)), None);
}
