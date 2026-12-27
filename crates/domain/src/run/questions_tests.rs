//! What an agent asks, the text that carries it to a person, and the answer made of what they chose.

use std::collections::BTreeMap;

use super::RunKey;
use super::pipeline::PipelineName;
use super::questions::{Question, Questions};
use crate::item::NoteText;

fn offering(text: &str, choices: &[&str]) -> Question {
    let choices: Vec<String> = choices.iter().map(|one| (*one).to_owned()).collect();
    Question::offering(text, &choices)
}

fn two() -> Questions {
    Questions::new(vec![
        offering("Which rate?", &["The published one", "None"]),
        offering("Which currency?", &[]),
    ])
    .unwrap()
}

const WRITTEN: &str = "1. Which rate?\n   a) The published one\n   b) None\n2. Which currency?\n";

#[test]
fn questions_are_read_back_from_the_text_a_person_gets() {
    assert_eq!(two().to_string(), WRITTEN);
    assert_eq!(Questions::read(WRITTEN.trim_end()), Some(two()));
    for other in [
        "",
        "Which rate?",
        "2. Which rate?",
        "   a) None",
        "1. Which rate?\n   b) None",
        "1. Which rate?\n   a) None\n   a) None",
        "1. Which rate?\n   a) None\n   b) None",
        "1. Which rate?\nand why",
    ] {
        assert_eq!(Questions::read(other), None, "{other:?}");
    }
}

#[test]
fn a_question_whose_choices_no_person_could_take_offers_none() {
    let longest = "a".repeat(Question::LONGEST_CHOICE);
    let longer = "a".repeat(Question::LONGEST_CHOICE + 1);
    for (choices, offers) in [
        (vec!["one", "two", "three", "four"], 4),
        (vec![" one ", longest.as_str()], 2),
        (vec!["one", "two", "three", "four", "five"], 0),
        (vec!["one", longer.as_str()], 0),
        (vec!["one", " one"], 0),
        (vec!["one", " "], 0),
        (vec!["one", "two\nlines"], 0),
        (vec!["one", "a\u{202e}b"], 0),
    ] {
        let question = offering("Which?", &choices);
        assert_eq!(question.choices().len(), offers, "{choices:?}");
    }
}

#[test]
fn questions_too_long_for_one_note_lose_choices_from_the_last_one_up_and_stay_whole_themselves() {
    let asked = |question: usize, choice: usize| {
        let choices: Vec<String> = ('a'..='d')
            .map(|first| format!("{first}{}", "b".repeat(choice - 1)))
            .collect();
        let one = Question::offering(&"q".repeat(question), &choices);
        Questions::new(vec![one; Questions::MOST]).unwrap()
    };
    for (question, choice, offered) in [
        (150, 40, [4, 4, 4, 4, 4]),
        (150, 60, [4, 4, 4, 0, 0]),
        (Question::LONGEST, Question::LONGEST_CHOICE, [0; 5]),
    ] {
        let asked = asked(question, choice);
        let choices: Vec<usize> = asked.all().iter().map(|one| one.choices().len()).collect();
        assert_eq!(choices, offered, "{question} and {choice}");
        assert!(asked.all().iter().all(|one| one.text().len() == question));
        let written = asked.to_string();
        assert_eq!(Questions::read(&written), Some(asked.clone()));
        let run = RunKey::parse(&"r".repeat(RunKey::MAX_CHARS)).unwrap();
        assert!(NoteText::parse(&asked.note(&run, u32::MAX)).is_ok());
    }
}

#[test]
fn a_note_is_known_as_the_question_of_its_run_and_of_no_other() {
    let run: RunKey = "r-1".parse().unwrap();
    let note = two().note(&run, 3);
    assert_eq!(
        note,
        format!(
            "Run r-1 asks:\n{WRITTEN}\nAnswer with: yw run answer r-1 \"<your answer>\"\n\nQuestion turn 3."
        )
    );
    assert_eq!(Questions::asked("r-1", &note), Some((WRITTEN, Some(3))));
    let older = note.strip_suffix("\n\nQuestion turn 3.").unwrap();
    assert_eq!(Questions::asked("r-1", older), Some((WRITTEN, None)));
    for (run, text) in [
        ("r-2", note.clone()),
        ("r-1", note.replace("answer r-1", "answer r-2")),
        ("r-1", format!("{note} I would take none.")),
        ("r-1", format!("{older}\nI would take none.")),
        ("r-1", WRITTEN.to_owned()),
    ] {
        assert_eq!(Questions::asked(run, &text), None, "{run}: {text}");
    }
}

#[test]
fn an_answer_says_what_was_chosen_and_leaves_no_question_without_one() {
    let answer = |taken: &[(usize, usize)], words: &str| {
        let taken: BTreeMap<usize, usize> = taken.iter().copied().collect();
        two().answered(&taken, words)
    };
    let both = answer(&[(1, 2)], " Euro. ");
    assert_eq!(both.as_deref(), Some("1. None\n\nEuro."));
    let words = answer(&[], "The usual one, in euro.");
    assert_eq!(words.as_deref(), Some("The usual one, in euro."));
    assert_eq!(answer(&[(1, 2)], " "), None, "nothing answers the second");
    for unknown in [(1, 0), (1, 3), (2, 1), (0, 1), (3, 1)] {
        assert_eq!(answer(&[unknown], "Euro."), None, "{unknown:?}");
    }

    let one = Questions::new(vec![offering("Which rate?", &["None"])]).unwrap();
    let chosen = one.answered(&BTreeMap::from([(1, 1)]), "");
    assert_eq!(chosen.as_deref(), Some("1. None"));
}

#[test]
fn an_approval_asks_of_the_step_by_its_name_and_offers_consent_alone() {
    let asks = Questions::approval(&PipelineName::parse("plan").unwrap());
    assert_eq!(
        asks.to_string(),
        "1. Approve what step `plan` says? Its answer is a note on this item.\n   a) Approve\n"
    );
}

#[test]
fn an_answer_is_a_choice_only_when_it_says_nothing_beside_it() {
    let asks = Questions::approval(&PipelineName::parse("plan").unwrap());
    let pressed = |words| asks.answered(&BTreeMap::from([(1, 1)]), words).unwrap();
    let (alone, with_words) = (pressed(""), pressed("Skip the cache."));
    for (answer, taken) in [
        (alone.as_str(), Some("Approve")),
        ("Approve", Some("Approve")),
        ("a", Some("Approve")),
        ("a)", Some("Approve")),
        ("a) Approve", Some("Approve")),
        ("1. a) Approve", Some("Approve")),
        (" APPROVE\n", Some("Approve")),
        ("A)", Some("Approve")),
        (with_words.as_str(), None),
        ("Approve, but skip the cache", None),
        ("a) Approve the first half", None),
        ("2. Approve", None),
        ("b", None),
        ("", None),
    ] {
        assert_eq!(asks.taken_alone(answer), taken, "{answer:?}");
    }

    let rate = Questions::new(vec![offering(
        "Which rate?",
        &["The published one", "None"],
    )]);
    assert_eq!(rate.unwrap().taken_alone("b) none"), Some("None"));
    // A letter is as good a choice of the one question as of the other.
    let both = Questions::new(vec![offering("Which rate?", &["None"]); 2]);
    assert_eq!(both.unwrap().taken_alone("a"), None);
}

#[test]
fn a_journal_keeps_what_was_asked_with_its_choices_and_reads_the_texts_of_an_older_one() {
    let written = serde_json::to_string(&two()).unwrap();
    assert_eq!(serde_json::from_str::<Questions>(&written).unwrap(), two());
    let older: Questions = serde_json::from_str(r#"["Which\nrate?"]"#).unwrap();
    assert_eq!(older.all()[0].text(), "Which\nrate?");
}
