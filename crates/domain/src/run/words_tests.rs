use time::{Duration, OffsetDateTime};

use super::RunState;
use super::words::{
    KeptWords, RunWords, SaidToRun, WordsRefused, WordsStand, decide_taking_back, decide_words,
};
use crate::item::SendingKey;

const AT: OffsetDateTime = OffsetDateTime::UNIX_EPOCH;

fn key(text: &str) -> SendingKey {
    SendingKey::parse(text).unwrap()
}

fn said(sending: &str) -> SaidToRun {
    SaidToRun {
        key: key(sending),
        text: RunWords::parse("Keep the old button.").unwrap(),
    }
}

fn kept(sending: &str, stand: WordsStand) -> KeptWords {
    KeptWords {
        said: said(sending),
        said_at: AT,
        stand,
    }
}

#[test]
fn a_run_hears_its_member_until_it_is_over_unless_its_agent_waits_for_an_answer() {
    for state in RunState::ALL {
        let expected = match state {
            RunState::WaitingForAnswer => Err(WordsRefused::Asks),
            RunState::Merged
            | RunState::Rejected
            | RunState::Answered
            | RunState::Failed
            | RunState::Stopped => Err(WordsRefused::Over),
            _ => Ok(true),
        };
        assert_eq!(
            decide_words(state, None, &said("a"), None, AT),
            expected,
            "{state:?}"
        );
    }
}

#[test]
fn words_wait_alone_and_are_replaced_only_until_the_run_has_them() {
    let waits = kept("a", WordsStand::Waiting);
    let asked = kept("a", WordsStand::Asked(AT));
    let heard = kept("a", WordsStand::Heard(AT));
    for (kept, instead_of, expected) in [
        (&waits, None, Err(WordsRefused::Others)),
        (&waits, Some("a"), Ok(true)),
        (&waits, Some("z"), Err(WordsRefused::Others)),
        (&asked, None, Err(WordsRefused::Others)),
        (&asked, Some("a"), Err(WordsRefused::Taken)),
        (&heard, None, Ok(true)),
        (&heard, Some("a"), Err(WordsRefused::Taken)),
        (&heard, Some("z"), Ok(true)),
    ] {
        let old = instead_of.map(key);
        let working = RunState::Implementing;
        let decided = decide_words(working, Some(kept), &said("b"), old.as_ref(), AT);
        assert_eq!(decided, expected, "{:?} for {instead_of:?}", kept.stand);
    }
}

#[test]
fn words_in_place_of_some_that_were_taken_back_are_kept_as_any_others() {
    let taken_back = key("a");
    let decided = decide_words(
        RunState::Implementing,
        None,
        &said("b"),
        Some(&taken_back),
        AT,
    );
    assert_eq!(decided, Ok(true));
}

#[test]
fn words_are_taken_back_until_the_run_has_them_and_a_second_time_without_a_refusal() {
    let state = RunState::Implementing;
    for (stand, expected) in [
        (WordsStand::Waiting, Ok(true)),
        (WordsStand::Asked(AT), Err(WordsRefused::Taken)),
        (WordsStand::Heard(AT), Err(WordsRefused::Taken)),
    ] {
        let kept = kept("a", stand);
        let back = decide_taking_back(state, Some(&kept), &key("a"), AT);
        assert_eq!(back, expected, "{stand:?}");
    }
    let others = kept("b", WordsStand::Waiting);
    for kept in [None, Some(&others)] {
        let again = decide_taking_back(state, kept, &key("a"), AT);
        assert_eq!(again, Ok(false), "{kept:?}");
    }
}

#[test]
fn words_a_run_at_rest_did_not_get_to_are_its_members_again_after_a_minute() {
    let asked = kept("a", WordsStand::Asked(AT));
    let minute = Duration::minutes(1);
    for (state, waited, is_free) in [
        (RunState::WaitingForCi, minute, false),
        (RunState::WaitingForPerson, minute - Duration::SECOND, false),
        (RunState::WaitingForPerson, minute, true),
        (RunState::Failed, Duration::ZERO, true),
    ] {
        let free = asked.are_free(state, AT + waited);
        assert_eq!(free, is_free, "{state:?} after {waited}");
    }
}

#[test]
fn the_same_sending_again_keeps_nothing_more_whatever_became_of_the_run() {
    for (state, stand) in [
        (RunState::Implementing, WordsStand::Heard(AT)),
        (RunState::WaitingForAnswer, WordsStand::Waiting),
        (RunState::Stopped, WordsStand::Asked(AT)),
    ] {
        let kept = kept("a", stand);
        let again = decide_words(state, Some(&kept), &said("a"), None, AT);
        assert_eq!(again, Ok(false), "{state:?}");
    }
}
