use super::{Answer, Found, LocalDifference, Meaning, Requested, TextOrigin, beginning};
use crate::digest::Digest;
use crate::evidence::{Evidence, Relation, TestResult};
use crate::gaps::{Gap, GapReason, StopReason};
use crate::names::RepositoryId;
use crate::snapshot::{Layer, Revision, Version};
use crate::terms::Origin;

fn answer(found: Found) -> Answer<Vec<String>> {
    let version = Version {
        repository: RepositoryId::parse("widgets").unwrap(),
        revision: Revision::parse(&"a".repeat(40)).unwrap(),
        layer: Layer::Working,
        snapshot: Digest::of(b"snapshot"),
        built_at: None,
    };
    Answer::new(
        Requested::Text("the working tree".into()),
        version,
        found,
        Vec::new(),
    )
}

#[test]
fn nothing_is_said_not_to_exist_while_something_is_not_known() {
    let gap = || vec![Gap::new(GapReason::MacroCall)];
    for (found, gaps, stopped, told) in [
        (Found::No, Vec::new(), None, Found::No),
        (Found::No, gap(), None, Found::Incomplete),
        (
            Found::No,
            Vec::new(),
            Some(StopReason::Time),
            Found::Incomplete,
        ),
        (Found::Yes, gap(), Some(StopReason::Depth), Found::Yes),
        (Found::Ambiguous, gap(), None, Found::Ambiguous),
    ] {
        let mut answer = answer(found);
        answer.add_gaps(gaps.clone());
        answer.stop(stopped);
        assert_eq!(answer.found(), told, "{found:?} {gaps:?} {stopped:?}");
    }
}

#[test]
fn a_received_answer_is_held_to_the_same_rule() {
    let mut incomplete = answer(Found::No);
    incomplete.add_gaps(vec![Gap::new(GapReason::MacroCall)]);
    let sent = serde_json::to_string(&incomplete)
        .unwrap()
        .replace("incomplete", "no");
    let received: Answer<Vec<String>> = serde_json::from_str(&sent).unwrap();
    assert_eq!(received, incomplete);
}

#[test]
fn an_answer_of_a_newer_version_is_read_and_claims_no_more_than_is_understood() {
    let sent = serde_json::to_string(&answer(Found::Yes)).unwrap();
    let newer = sent
        .replace(r#""found":"yes""#, r#""found":"likely""#)
        .replace(
            r#"{"kind":"working"}"#,
            r#"{"kind":"stashed","entry":{"number":2}}"#,
        )
        .replacen('{', r#"{"mood":["good"],"#, 1);
    let read: Answer<Vec<String>> = serde_json::from_str(&newer).unwrap();
    assert_eq!(read.found(), Found::Incomplete);
    assert_eq!(read.actual.layer, Layer::Other);

    let unknown = r#""from the future""#;
    assert_eq!(
        serde_json::from_str::<GapReason>(unknown).unwrap(),
        GapReason::Other
    );
    assert_eq!(
        serde_json::from_str::<Relation>(unknown).unwrap(),
        Relation::Other
    );
    assert_eq!(
        serde_json::from_str::<Origin>(unknown).unwrap(),
        Origin::Assumed
    );
    assert_eq!(
        serde_json::from_str::<TestResult>(unknown).unwrap(),
        TestResult::Unknown
    );
    assert_eq!(
        serde_json::from_str::<TextOrigin>(unknown).unwrap(),
        TextOrigin::None
    );
    assert_eq!(
        serde_json::from_str::<LocalDifference>(r#"{"state":"folded"}"#).unwrap(),
        LocalDifference::NotCompared
    );
    assert_eq!(
        serde_json::from_str::<Meaning>(unknown).unwrap(),
        Meaning::NotReady
    );
    assert_eq!(
        serde_json::from_str::<Evidence>(r#"{"kind":"oracle","certainty":1}"#).unwrap(),
        Evidence::Other
    );
}

#[test]
fn the_beginning_of_a_text_ends_with_a_whole_line_or_a_whole_letter() {
    let lines = |count: usize| "one\r\n".repeat(count);
    let twelve = lines(12);
    let twelve = twelve.strip_suffix("\r\n").unwrap();
    let long = "é".repeat(1_000);
    for (text, shown) in [
        (lines(12), twelve),
        (lines(13), twelve),
        (long.clone(), &*long),
        (format!("{long}e"), &*long),
        // The last letter would end one byte behind the limit.
        (format!("e{long}"), &format!("e{}", "é".repeat(999))),
    ] {
        assert_eq!(beginning(&text), shown);
    }
}
