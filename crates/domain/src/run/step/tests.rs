use super::*;
use crate::item::{FileKind, FileName, SendingKey};
use crate::run::words::{WordPicture, WordPictures};
use crate::testing::at;

/// `count` numbered lines.
fn lines(count: usize) -> String {
    (0..count).map(|line| format!("line {line}\n")).collect()
}

#[test]
fn a_long_text_keeps_its_beginning_and_its_end_at_whole_lines() {
    let text = lines(20_000);
    let kept = StepText::of(&text);
    assert!(kept.start().starts_with("line 0\n"));
    assert!(kept.start().ends_with('\n'));
    assert!(kept.end().starts_with("line "));
    assert!(kept.end().ends_with("line 19999\n"));
    assert!(kept.start().len() + kept.end().len() <= StepText::MAX_BYTES);
    assert_eq!(
        kept.start().len() + kept.end().len() + usize::try_from(kept.left_out()).unwrap(),
        text.len()
    );
}

#[test]
fn a_text_is_cut_only_when_it_is_longer_than_a_step_keeps_and_never_inside_a_letter() {
    let most = "a".repeat(StepText::MAX_BYTES);
    assert_eq!(StepText::of(&most).left_out(), 0);
    assert_eq!(StepText::of(&most).start(), most);

    let letters = "щ".repeat(StepText::MAX_BYTES);
    let kept = StepText::of(&letters);
    assert!(kept.start().chars().all(|letter| letter == 'щ'));
    assert!(kept.end().chars().all(|letter| letter == 'щ'));
    assert!(kept.left_out() > 0);
}

#[test]
fn a_text_whose_end_nobody_knows_says_how_much_is_missing() {
    let kept = StepText::beginning("line 0\n", 142_890);
    assert_eq!((kept.start(), kept.end()), ("line 0\n", ""));
    assert_eq!(kept.left_out(), 142_883);

    let whole = StepText::beginning("all of it", 9);
    assert_eq!(whole.left_out(), 0);
}

#[test]
fn a_text_from_elsewhere_is_no_longer_than_a_step_keeps_and_ends_only_after_a_cut() {
    let read = |json: &str| serde_json::from_str::<StepText>(json);
    assert!(read(r#"{"start":"a"}"#).is_ok());
    assert!(read(r#"{"start":"a","left_out":3,"end":"b"}"#).is_ok());
    assert!(read(r#"{"start":"a","end":"b"}"#).is_err());
    let long = "a".repeat(StepText::MAX_BYTES);
    assert!(read(&format!(r#"{{"start":"{long}","left_out":1,"end":"b"}}"#)).is_err());
}

#[test]
fn a_line_is_the_words_of_a_text_and_nothing_makes_none() {
    let line = StepLine::of("python3 - <<'EOF'\n  print(1)\nEOF\n").unwrap();
    assert_eq!(line.as_str(), "python3 - <<'EOF' print(1) EOF");
    assert_eq!(StepLine::of(" \n\t"), None);
    assert!(StepLine::parse("two\nlines").is_err());
}

#[test]
fn a_name_of_a_call_can_be_seen() {
    assert!(StepId::parse("toolu_01V4MUWhzWiffUvSwL7uocoq").is_ok());
    for bad in ["", "two words", "a\nb", "щ", &"a".repeat(129)] {
        assert!(StepId::parse(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn a_plan_keeps_as_many_entries_as_it_may_have() {
    let entry = PlanEntry {
        text: StepLine::of("Read the ledger").unwrap(),
        state: PlanState::Waiting,
    };
    let plan = Plan::of(vec![entry; Plan::MAX + 1]).unwrap();
    assert_eq!(plan.entries().len(), Plan::MAX);
    assert_eq!(Plan::of([]), None);
}

/// The form a step travels in and is stored in for as long as the run's steps are kept.
#[test]
fn a_step_travels_as_one_object_that_names_its_kind() {
    let step = RunStep {
        seq: 12,
        at: at(0),
        agent: Some(StepId::parse("a2ead943").unwrap()),
        body: RunStepBody::Answered {
            call: StepId::parse("c-1").unwrap(),
            failed: true,
            exit: Some(3),
            output: StepText::of("total is wrong"),
        },
    };
    let json = serde_json::to_value(&step).unwrap();
    assert_eq!(
        json,
        serde_json::json!({
            "seq": 12,
            "at": json["at"],
            "agent": "a2ead943",
            "kind": "answered",
            "call": "c-1",
            "failed": true,
            "exit": 3,
            "output": { "start": "total is wrong" },
        })
    );
    assert_eq!(serde_json::from_value::<RunStep>(json).unwrap(), step);

    let lost: RunStep = serde_json::from_str(
        r#"{"seq":13,"at":"2026-03-01T10:00:00Z","agent":null,"kind":"lost"}"#,
    )
    .unwrap();
    assert_eq!(lost.body, RunStepBody::Lost);

    let bare = r#"{"seq":14,"at":"2026-03-01T10:00:00Z","agent":null,"kind":"told","text":{"start":"Keep it."}}"#;
    let told: RunStep = serde_json::from_str(bare).unwrap();
    let body = RunStepBody::Told {
        text: StepText::of("Keep it."),
        pictures: WordPictures::default(),
    };
    assert_eq!(told.body, body);
    assert_eq!(serde_json::to_string(&told).unwrap(), bare);
}

#[test]
fn a_step_weighs_what_is_told_of_the_pictures_it_names() {
    let told = |pictures| RunStep {
        seq: 14,
        at: at(0),
        agent: None,
        body: RunStepBody::Told {
            text: StepText::of("Keep it."),
            pictures: WordPictures::new(pictures).unwrap(),
        },
    };
    let picture = |key: &str| WordPicture {
        key: SendingKey::parse(key).unwrap(),
        name: FileName::parse("cart.png").unwrap(),
        kind: FileKind::Png,
        size: 640,
    };
    let named = told(vec![picture("p-1"), picture("p-22")]).weight();
    let names = 2 * "cart.png".len() + "p-1".len() + "p-22".len();
    assert_eq!(named - told(Vec::new()).weight(), bytes(names));
}
