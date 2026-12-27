//! What a text for people beside this machine keeps to itself.

use yw_domain::run::questions::{Question, Questions, QuestionsError};

use crate::{public_answer, public_questions};

#[test]
fn an_answer_loses_the_directories_of_the_machine_and_its_control_characters_and_nothing_else() {
    let private = [
        "/home/alice",
        "/home/alice/trees/w1",
        "/state/runs",
        "/mnt/state/runs/r-1/item-files/",
    ];
    for (said, told) in [
        (
            "In /home/alice/trees/w1/src/refund.rs:12, not /home/alice.",
            "In src/refund.rs:12, not ..",
        ),
        (
            "Says /mnt/state/runs/r-1/item-files/3-steps.txt of /state/runs/r-2.",
            "Says 3-steps.txt of r-2.",
        ),
        // A control character within the name of a directory, and one that parts it from a word.
        ("/home/al\u{7}ice/notes", "notes"),
        ("see\u{0}/home/alice/notes", "seenotes"),
        ("\u{1b}bold\u{85} end\r\n\n\tcode\n", "bold end\n\n\tcode\n"),
        (
            "  Fixes #7, says @bob.\nCo-authored-by: Bob <bob@example.com>\n",
            "  Fixes #7, says @bob.\nCo-authored-by: Bob <bob@example.com>\n",
        ),
    ] {
        assert_eq!(public_answer(said, &private), told, "{said:?}");
    }
}

#[test]
fn a_question_and_its_choices_lose_the_directories_of_the_machine_and_what_is_left_has_to_be_usable()
 {
    let asked = |text: &str, choices: &[&str]| {
        let choices: Vec<String> = choices.iter().map(|&one| one.to_owned()).collect();
        let questions = Questions::new(vec![Question::offering(text, &choices)]).unwrap();
        public_questions(&questions, &["/home/alice", "/home/alice/w1"])
    };
    for (text, choices, told) in [
        (
            "Is /home/alice/w1/a.rs right?",
            ["Keep /home/alice/w1/a.rs", "Drop it"],
            "1. Is a.rs right?\n   a) Keep a.rs\n   b) Drop it\n",
        ),
        ("Which?", ["/home/alice/a.rs", "a.rs"], "1. Which?\n"),
    ] {
        assert_eq!(asked(text, &choices).unwrap().to_string(), told);
    }
    assert_eq!(asked("/home/alice/", &["Yes"]), Err(QuestionsError::Length));
}
