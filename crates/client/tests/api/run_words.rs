//! What a member says to the agent of a run of theirs, as the process at the run's work reads it.

use serde_json::json;
use time::OffsetDateTime;

use yw_client::Client;
use yw_client::api::{NewItem, NewRunWords};
use yw_domain::item::{FileKind, SendingKey};
use yw_domain::run::agents::{AgentProgramName, RunAgent};
use yw_domain::run::sessions::RunSessions;
use yw_domain::run::wishes::{TakesWithWords, WishKind, WordsWish};
use yw_domain::run::words::{PictureKeys, WordPicture};
use yw_domain::run::{RunItem, RunItems, RunKey, RunReport, RunStanding, RunState};

use crate::support::{World, client, run};

const SHOT: &[u8] = b"\x89PNG\r\n\x1a\n\xff\0";

fn key(text: &str) -> SendingKey {
    SendingKey::parse(text).unwrap()
}

/// A run of this member's whose agent is at its work, on a machine that can do every wish.
fn reported(member: &Client) -> RunKey {
    let agent = RunAgent {
        program: AgentProgramName::parse("some-agent").unwrap(),
        model: None,
        effort: None,
    };
    let sessions = RunSessions::begun(None, agent, OffsetDateTime::UNIX_EPOCH);
    let new = NewItem::new(None, "Round the bill".parse().unwrap());
    let item = run(member.create_item(&new)).unwrap().item.id;
    let run_key = RunKey::parse("r-0123456789ab").unwrap();
    let report = RunReport {
        seq: 1,
        standing: RunStanding {
            state: RunState::Implementing,
            held_up: false,
            round: 1,
            checks: None,
        },
        reason: None,
        items: RunItems::new(vec![RunItem {
            item,
            claimed_at: None,
        }])
        .unwrap(),
        machine: None,
        spending: None,
        story: None,
        pipeline: None,
        sessions: Some(sessions.taking(WishKind::all().collect())),
        began: None,
        drift: None,
    };
    run(member.report_run(&run_key, &report)).unwrap();
    run_key
}

/// What is said under `sending`, and which pictures go with it when any are named.
fn words(sending: &str, instead_of: Option<&str>, pictures: Option<&[&str]>) -> NewRunWords {
    let named = |keys: &[&str]| PictureKeys::new(keys.iter().map(|text| key(text)).collect());
    NewRunWords {
        key: key(sending),
        text: "Put it there.".parse().unwrap(),
        instead_of: instead_of.map(key),
        pictures: pictures.map(|keys| named(keys).unwrap()),
        wish: None,
    }
}

/// Whoever comes for words and gives an agent their pictures, and can do these wishes.
fn taking(wishes: impl IntoIterator<Item = WishKind>) -> TakesWithWords {
    TakesWithWords {
        pictures: true,
        wishes: wishes.into_iter().collect(),
    }
}

#[test]
fn a_run_is_given_words_with_their_pictures_and_what_each_picture_holds_until_it_is_gone() {
    let world = World::new();
    let bob = world.client(&world.bob);
    let key = reported(&bob);
    let page = world.server.browser(&world.bob).unwrap();
    let words = format!("/ui/api/runs/{key}/words");
    page.put_file(&format!("{words}/pictures/p-1?name=cart.png"), SHOT)
        .unwrap();
    let says = json!({"key": "w-1", "text": "Put it there.", "pictures": ["p-1"]});
    page.put(&words, &says).unwrap();

    let shows = taking([]);
    let waits = run(bob.words_waiting_for(&key, &shows)).unwrap().unwrap();
    let taken = run(bob.take_run_words(&key, &shows, None)).unwrap();
    assert_eq!(taken.as_ref(), Some(&waits));
    let [picture] = waits.pictures.all() else {
        panic!("{waits:?}");
    };
    assert_eq!(picture.key, SendingKey::parse("p-1").unwrap());
    assert_eq!(run(bob.run_word_picture(&key, picture)).unwrap(), SHOT);

    let mut gone = picture.clone();
    gone.key = SendingKey::parse("p-2").unwrap();
    let refused = run(bob.run_word_picture(&key, &gone)).unwrap_err();
    assert_eq!(refused.code(), "not_found");
}

#[test]
fn a_picture_goes_ahead_under_its_name_and_comes_back_only_while_no_words_name_it() {
    let world = World::new();
    let bob = world.client(&world.bob);
    let of_run = reported(&bob);
    let name = "cart total.png".parse().unwrap();
    let send = |picture: &str| {
        let picture = key(picture);
        run(bob.send_word_picture(&of_run, &picture, &name, SHOT.to_vec()))
    };
    let sent = send("p-1").unwrap();
    let picture = WordPicture {
        key: key("p-1"),
        name: name.clone(),
        kind: FileKind::Png,
        size: SHOT.len().try_into().unwrap(),
    };
    assert_eq!(sent, picture);
    assert_eq!(run(bob.run_word_picture(&of_run, &sent)).unwrap(), SHOT);

    assert!(run(bob.take_back_word_picture(&of_run, &sent.key)).unwrap());
    let gone = run(bob.run_word_picture(&of_run, &sent)).unwrap_err();
    assert_eq!(gone.code(), "not_found");

    send("p-2").unwrap();
    run(bob.say_to_run(&of_run, &words("w-1", None, Some(&["p-2"])))).unwrap();
    assert!(!run(bob.take_back_word_picture(&of_run, &key("p-2"))).unwrap());

    let route = format!("/v1/runs/{of_run}/words/pictures/p-3");
    world.server.omit_route_once("PUT", &route);
    assert_eq!(send("p-3").unwrap_err().code(), "server_too_old");
}

#[test]
fn words_go_with_the_pictures_they_name_in_order_and_with_those_they_replace_when_they_name_none() {
    let world = World::new();
    let bob = world.client(&world.bob);
    let of_run = reported(&bob);
    let name = "cart.png".parse().unwrap();
    for picture in ["p-1", "p-2", "p-3"] {
        run(bob.send_word_picture(&of_run, &key(picture), &name, SHOT.to_vec())).unwrap();
    }
    for (said, wait) in [
        (
            words("w-1", None, Some(&["p-2", "p-1"])),
            ["p-2", "p-1"].as_slice(),
        ),
        (words("w-2", Some("w-1"), None), &["p-2", "p-1"]),
        (words("w-3", Some("w-2"), Some(&["p-3"])), &["p-3"]),
    ] {
        run(bob.say_to_run(&of_run, &said)).unwrap();
        let waits = run(bob.words_waiting_for(&of_run, &taking([])));
        let waits = waits.unwrap().unwrap();
        assert_eq!(waits.key, said.key);
        let pictures = waits.pictures.all().iter();
        let pictures: Vec<&str> = pictures.map(|picture| picture.key.as_str()).collect();
        assert_eq!(pictures, wait, "{}", said.key);
    }
}

#[test]
fn a_wish_goes_with_words_and_those_that_replace_them_until_it_is_taken_away() {
    let world = World::new();
    let bob = world.client(&world.bob);
    let of_run = reported(&bob);
    let every = taking(WishKind::all());
    let anew = WordsWish::new(true, None).unwrap();
    for (said, wish, waits) in [
        (
            words("w-1", None, None),
            Some(Some(anew.clone())),
            Some(&anew),
        ),
        (words("w-2", Some("w-1"), None), None, Some(&anew)),
        (words("w-3", Some("w-2"), None), Some(None), None),
        (
            words("w-4", Some("w-3"), None),
            Some(Some(anew.clone())),
            Some(&anew),
        ),
    ] {
        let said = NewRunWords { wish, ..said };
        run(bob.say_to_run(&of_run, &said)).unwrap();
        let read = run(bob.words_waiting_for(&of_run, &every));
        let read = read.unwrap().unwrap();
        assert_eq!((&read.key, read.wish.as_ref()), (&said.key, waits));
    }

    let another = taking([WishKind::Agents]);
    let looked = run(bob.words_waiting_for(&of_run, &another)).unwrap();
    assert_eq!(looked, None);
    for (takes, seen, is_given) in [
        (&another, "w-4", false),
        (&every, "w-3", false),
        (&every, "w-4", true),
    ] {
        let taken = run(bob.take_run_words(&of_run, takes, Some(&key(seen))));
        assert_eq!(taken.unwrap().is_some(), is_given, "{takes:?} saw {seen}");
    }
}

#[test]
fn a_server_that_says_nothing_of_the_sessions_of_runs_does_not_know_them() {
    let world = World::new();
    let bob = world.client(&world.bob);
    assert!(run(bob.run_sessions_supported()).unwrap());
    let route = "/v1/runs/capabilities";
    world.server.omit_route_once("GET", route);
    assert!(!run(bob.run_sessions_supported()).unwrap());
    let older = yw_test_server::fixed_answer(200, "application/json", r#"{"pool":true}"#).unwrap();
    let bob = client(&older, &world.bob.token);
    assert!(!run(bob.run_sessions_supported()).unwrap());
}
