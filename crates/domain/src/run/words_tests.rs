use time::{Duration, OffsetDateTime};

use super::RunState;
use super::wishes::{ChosenAgents, TakesWithWords, WishKind, WishKinds, WordsWish};
use super::words::{
    KeptWords, RunWords, SaidToRun, WordPicture, WordPictures, WordPicturesError, WordsAnswer,
    WordsRefused, WordsStand, decide_giving, decide_taking_back, decide_words,
};
use crate::item::{FileKind, FileName, SendingKey};

const AT: OffsetDateTime = OffsetDateTime::UNIX_EPOCH;

fn key(text: &str) -> SendingKey {
    SendingKey::parse(text).unwrap()
}

fn said(sending: &str) -> SaidToRun {
    SaidToRun {
        key: key(sending),
        text: RunWords::parse("Keep the old button.").unwrap(),
        pictures: WordPictures::default(),
        wish: None,
    }
}

fn picture(sending: &str, kind: FileKind) -> WordPicture {
    WordPicture {
        key: key(sending),
        name: FileName::parse("cart.png").unwrap(),
        kind,
        size: 640,
    }
}

fn kept(sending: &str, stand: WordsStand) -> KeptWords {
    KeptWords {
        said: said(sending),
        said_at: AT,
        stand,
        too_old_came_at: None,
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
            decide_words(state, None, &key("a"), None, AT),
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
        let decided = decide_words(working, Some(kept), &key("b"), old.as_ref(), AT);
        assert_eq!(decided, expected, "{:?} for {instead_of:?}", kept.stand);
    }
}

#[test]
fn words_in_place_of_some_that_were_taken_back_are_kept_as_any_others() {
    let taken_back = key("a");
    let decided = decide_words(
        RunState::Implementing,
        None,
        &key("b"),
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
        let again = decide_words(state, Some(&kept), &key("a"), None, AT);
        assert_eq!(again, Ok(false), "{state:?}");
    }
}

#[test]
fn words_wait_for_a_yw_that_takes_all_that_goes_with_them_and_say_since_when_another_came() {
    let shown = WordPictures::new(vec![picture("p-1", FileKind::Png)]).unwrap();
    let bare = WordPictures::default();
    let new_session = || WordsWish::new(true, None).ok();
    let both = || WordsWish::new(true, Some(ChosenAgents { profile: None })).ok();
    let review = || {
        let agents = Some(ChosenAgents { profile: None });
        Some(WordsWish::for_review(agents))
    };
    let nothing: &[WishKind] = &[];
    let one = &[WishKind::NewSession];
    let every = &[WishKind::NewSession, WishKind::Agents];
    let now = AT + Duration::minutes(5);
    for (pictures, wish, takes, came_at, are_given, too_old_came_at) in [
        (&bare, None, (false, nothing), None, true, None),
        (&shown, None, (false, every), None, false, Some(now)),
        (&shown, None, (false, every), Some(AT), false, Some(AT)),
        (&shown, None, (true, nothing), Some(AT), true, None),
        (
            &bare,
            new_session(),
            (true, nothing),
            None,
            false,
            Some(now),
        ),
        (&bare, both(), (true, one), Some(AT), false, Some(AT)),
        (&bare, new_session(), (false, one), Some(AT), true, None),
        // A yw that changes the agent for a run would have that agent work on these words.
        (&bare, review(), (true, every), None, false, Some(now)),
    ] {
        let mut words = kept("a", WordsStand::Waiting);
        words.said.pictures = pictures.clone();
        words.said.wish = wish.clone();
        words.too_old_came_at = came_at;
        let (pictures, kinds) = takes;
        let takes = TakesWithWords {
            pictures,
            wishes: kinds.iter().copied().collect::<WishKinds>(),
        };
        let answer = decide_giving(&words, &takes, now);
        let expected = WordsAnswer {
            are_given,
            too_old_came_at,
        };
        assert_eq!(answer, expected, "{wish:?} for {takes:?} after {came_at:?}");
    }
}

#[test]
fn words_take_up_to_ten_pictures_each_of_them_once() {
    let numbered = |most: usize| -> Vec<WordPicture> {
        let keys = (0..most).map(|number| format!("p-{number}"));
        keys.map(|key| picture(&key, FileKind::Png)).collect()
    };
    let ten = WordPictures::new(numbered(10)).unwrap();
    assert_eq!(ten.all(), numbered(10), "in the order they were added");
    let twice = ["p-1", "p-2", "p-1"].map(|key| picture(key, FileKind::Jpeg));
    let text = [picture("p-1", FileKind::Text)];
    for refused in [numbered(11), twice.to_vec(), text.to_vec()] {
        let answer = WordPictures::new(refused.clone());
        assert_eq!(answer, Err(WordPicturesError), "{refused:?}");
    }
}

#[test]
fn words_travel_with_their_pictures_and_their_wish_and_without_either_as_text_alone() {
    let bare = r#"{"key":"w-1","text":"Keep the old button."}"#;
    assert_eq!(serde_json::to_string(&said("w-1")).unwrap(), bare);
    assert_eq!(
        serde_json::from_str::<SaidToRun>(bare).unwrap(),
        said("w-1")
    );

    let shown = SaidToRun {
        pictures: WordPictures::new(vec![picture("p-1", FileKind::Png)]).unwrap(),
        wish: WordsWish::new(true, None).ok(),
        ..said("w-1")
    };
    let mut json = serde_json::to_value(&shown).unwrap();
    let listed = serde_json::json!([
        { "key": "p-1", "name": "cart.png", "kind": "png", "size": 640 }
    ]);
    assert_eq!(json["pictures"], listed);
    assert_eq!(json["wish"], serde_json::json!({ "new_session": true }));
    assert_eq!(
        serde_json::from_value::<SaidToRun>(json.clone()).unwrap(),
        shown
    );
    let first = json["pictures"][0].clone();
    json["pictures"].as_array_mut().unwrap().push(first);
    assert!(
        serde_json::from_value::<SaidToRun>(json).is_err(),
        "the same picture twice"
    );
}
