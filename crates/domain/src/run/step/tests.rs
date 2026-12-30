use super::*;
use crate::item::{FileKind, FileName, SendingKey};
use crate::paths::RelPath;
use crate::run::sessions::SessionNumber;
use crate::run::turns::{FilesWentBack, GoBackTo, ReturnNumber, TurnNumber};
use crate::run::wishes::{ChosenAgents, WordsWish};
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
        session: None,
        turn: None,
        body: RunStepBody::Answered {
            call: StepId::parse("c-1").unwrap(),
            failed: true,
            exit: Some(3),
            refused: None,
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
        wish: None,
    };
    assert_eq!(told.body, body);
    assert_eq!(serde_json::to_string(&told).unwrap(), bare);

    let bare = r#"{"seq":15,"at":"2026-03-01T10:00:00Z","agent":null,"kind":"said","text":{"start":"Done."}}"#;
    let said: RunStep = serde_json::from_str(bare).unwrap();
    assert_eq!(serde_json::to_string(&said).unwrap(), bare);
}

/// What is told of a step beside the fields every one of its kind has.
#[test]
fn a_step_travels_with_its_session_what_refused_its_call_what_was_wished_and_what_a_review_found() {
    for (name, refusal) in [
        ("can_allow", Refusal::CanAllow),
        ("never", Refusal::Never),
        ("unknown", Refusal::Unknown),
    ] {
        let told = format!(
            r#"{{"seq":12,"at":"2026-03-01T10:00:00Z","agent":null,"session":2,"kind":"answered","call":"c-1","failed":true,"exit":null,"refused":"{name}","output":{{"start":"Not allowed."}}}}"#
        );
        let step: RunStep = serde_json::from_str(&told).unwrap();
        assert!(
            matches!(step.body, RunStepBody::Answered { refused, .. } if refused == Some(refusal)),
            "{name}"
        );
        assert_eq!(serde_json::to_string(&step).unwrap(), told);
    }

    let told = r#"{"seq":13,"at":"2026-03-01T10:00:00Z","agent":null,"kind":"said","text":{"start":"Two things."},"review":{"decision":"revise","findings":[{"path":"src/refund.rs","line":12,"text":{"start":"The fee is kept."}}],"left_out":3}}"#;
    let step: RunStep = serde_json::from_str(told).unwrap();
    assert_eq!(serde_json::to_string(&step).unwrap(), told);

    let told = r#"{"seq":14,"at":"2026-03-01T10:00:00Z","agent":null,"kind":"told","text":{"start":"Try anew."},"wish":{"new_session":true,"agents":{"profile":null}}}"#;
    let step: RunStep = serde_json::from_str(told).unwrap();
    let usual = ChosenAgents { profile: None };
    assert!(
        matches!(&step.body, RunStepBody::Told { wish, .. } if *wish == WordsWish::new(true, Some(usual)).ok())
    );
    assert_eq!(serde_json::to_string(&step).unwrap(), told);

    let nothing = ReviewSaid::of(ReviewDecision::Approve, []);
    assert_eq!(
        serde_json::to_value(&nothing).unwrap(),
        serde_json::json!({ "decision": "approve", "findings": [] })
    );
    for unshown in [true, false] {
        let review = nothing.clone().on_request(OnRequest { unshown });
        let sent = serde_json::to_value(&review).unwrap();
        assert_eq!(
            sent["on_request"],
            serde_json::json!({ "unshown": unshown })
        );
        assert_eq!(serde_json::from_value::<ReviewSaid>(sent).unwrap(), review);
    }
}

#[test]
fn a_review_that_ended_without_a_decision_travels_with_its_reason() {
    for (code, why) in [
        ("stopped", NoReview::Stopped),
        ("limit", NoReview::Limit),
        ("work_changed", NoReview::WorkChanged),
        ("failed", NoReview::Failed),
        ("a_reason_of_a_newer_yw", NoReview::Failed),
    ] {
        let told = format!(
            r#"{{"seq":15,"at":"2026-03-01T10:00:00Z","agent":null,"kind":"not_reviewed","why":"{code}"}}"#
        );
        let step: RunStep = serde_json::from_str(&told).unwrap();
        assert_eq!(step.body, RunStepBody::NotReviewed { why }, "{code}");
        let again = serde_json::to_string(&step).unwrap();
        assert_eq!(serde_json::from_str::<RunStep>(&again).unwrap(), step);
    }
}

#[test]
fn a_step_travels_with_the_turn_it_ended_and_a_return_with_where_it_led_and_what_became_of_the_files()
 {
    let told = r#"{"seq":16,"at":"2026-03-01T10:00:00Z","agent":null,"session":2,"turn":4,"kind":"said","text":{"start":"Done."}}"#;
    let step: RunStep = serde_json::from_str(told).unwrap();
    assert_eq!(step.turn, TurnNumber::new(4).ok());
    assert_eq!(serde_json::to_string(&step).unwrap(), told);

    let number = ReturnNumber::new(2).unwrap();
    let turn = GoBackTo::After(TurnNumber::new(4).unwrap());
    let before = GoBackTo::Before(ReturnNumber::new(1).unwrap());
    let reply = r#","reply":{"start":"Done."}"#;
    for (code, files, to, place, reply) in [
        ("kept", FilesWentBack::Kept, r#"{"turn":4}"#, turn, reply),
        (
            "brought",
            FilesWentBack::Brought,
            r#"{"return":1}"#,
            before,
            "",
        ),
        ("same", FilesWentBack::Same, r#"{"turn":4}"#, turn, ""),
    ] {
        let told = format!(
            r#"{{"seq":17,"at":"2026-03-01T10:00:00Z","agent":null,"kind":"went_back","return":2,"to":{to},"files":"{code}"{reply}}}"#
        );
        let step: RunStep = serde_json::from_str(&told).unwrap();
        let body = RunStepBody::WentBack {
            number,
            to: place,
            files,
            reply: (!reply.is_empty()).then(|| StepText::of("Done.")),
        };
        assert_eq!(step.body, body, "{code}");
        assert_eq!(serde_json::to_string(&step).unwrap(), told);
    }
    let newer = r#"{"seq":17,"at":"2026-03-01T10:00:00Z","agent":null,"kind":"went_back","return":2,"to":{"turn":4},"files":"in_part"}"#;
    let step: RunStep = serde_json::from_str(newer).unwrap();
    assert!(
        matches!(step.body, RunStepBody::WentBack { files, .. } if files == FilesWentBack::Kept)
    );
}

#[test]
fn a_step_that_names_no_session_is_of_the_first() {
    let of = |session| RunStep {
        seq: 1,
        at: at(0),
        agent: None,
        session,
        turn: None,
        body: RunStepBody::Lost,
    };
    let second = SessionNumber::new(2).unwrap();
    assert_eq!(of(None).in_session(), SessionNumber::FIRST);
    assert_eq!(of(Some(second)).in_session(), second);
}

/// What a review found at line 7 of a file whose path is 8 bytes long, each finding a text of so many
/// bytes.
fn review(texts: &[usize]) -> ReviewSaid {
    let path = RelPath::parse("src/a.rs").unwrap();
    let texts: Vec<String> = texts.iter().map(|&length| "a".repeat(length)).collect();
    let found = texts.iter().map(|text| (path.clone(), 7, text.as_str()));
    ReviewSaid::of(ReviewDecision::Revise, found)
}

#[test]
fn a_review_keeps_its_first_findings_and_counts_those_it_has_no_room_for() {
    const EIGHTH: usize = 2048 - "src/a.rs".len();
    let one_too_long = [vec![EIGHTH; 7], vec![EIGHTH + 1, 1]].concat();
    for (texts, kept, left_out) in [
        (vec![1; 100], 100, 0),
        (vec![1; 101], 100, 1),
        (vec![EIGHTH; 8], 8, 0),
        (one_too_long, 7, 2),
    ] {
        let review = review(&texts);
        let told = (review.findings().len(), review.left_out());
        assert_eq!(told, (kept, left_out), "of {}", texts.len());
        let sent = serde_json::to_value(&review).unwrap();
        assert_eq!(serde_json::from_value::<ReviewSaid>(sent).unwrap(), review);
    }
}

#[test]
fn a_finding_keeps_the_first_2_kib_of_its_text_and_a_line_that_exists() {
    for (length, left_out) in [(2048, 0), (2049, 1)] {
        let review = review(&[length]);
        let text = review.findings()[0].text();
        assert_eq!((text.start().len(), text.left_out()), (2048, left_out));
    }

    let path = RelPath::parse("src/refund.rs").unwrap();
    let whole_file = ReviewSaid::of(ReviewDecision::Revise, [(path, 0, "No test runs it.")]);
    assert_eq!(whole_file.findings()[0].line(), 1);
}

#[test]
fn a_review_from_elsewhere_keeps_to_the_same_bounds() {
    let read = |line: u32, texts: &[usize]| {
        let finding = |&length: &usize| serde_json::json!({ "path": "src/a.rs", "line": line, "text": { "start": "a".repeat(length) } });
        let findings: Vec<_> = texts.iter().map(finding).collect();
        serde_json::from_value::<ReviewSaid>(
            serde_json::json!({ "decision": "revise", "findings": findings }),
        )
    };
    assert!(read(1, &[2048]).is_ok());
    for (line, texts) in [
        (0, vec![1]),
        (1, vec![2049]),
        (1, vec![1; 101]),
        (1, vec![2041; 8]),
    ] {
        let count = texts.len();
        assert!(read(line, &texts).is_err(), "{count} at line {line}");
    }
}

#[test]
fn a_step_weighs_what_is_told_of_its_pictures_what_a_review_found_and_the_reply_gone_back_to() {
    let step = |body| RunStep {
        seq: 14,
        at: at(0),
        agent: None,
        session: None,
        turn: None,
        body,
    };
    let told = |pictures| {
        step(RunStepBody::Told {
            text: StepText::of("Keep it."),
            pictures: WordPictures::new(pictures).unwrap(),
            wish: None,
        })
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

    let said = |review| {
        step(RunStepBody::Said {
            text: StepText::of("Two things."),
            review,
        })
    };
    let found = said(Some(review(&[10, 20]))).weight();
    let findings = 2 * "src/a.rs".len() + 10 + 20;
    assert_eq!(found - said(None).weight(), bytes(findings));

    let went_back = |reply| {
        step(RunStepBody::WentBack {
            number: ReturnNumber::new(1).unwrap(),
            to: GoBackTo::After(TurnNumber::new(1).unwrap()),
            files: FilesWentBack::Kept,
            reply,
        })
    };
    let reply = went_back(Some(StepText::of("Done."))).weight();
    assert_eq!(reply - went_back(None).weight(), bytes("Done.".len()));
}
