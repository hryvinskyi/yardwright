//! What a member says to the agent of a run of theirs, as the process at the run's work reads it.

use serde_json::json;

use yw_client::api::NewItem;
use yw_domain::item::SendingKey;
use yw_domain::run::{RunItem, RunItems, RunKey, RunReport, RunStanding, RunState};

use crate::support::{World, run};

const SHOT: &[u8] = b"\x89PNG\r\n\x1a\n\xff\0";

#[test]
fn a_run_is_given_words_with_their_pictures_and_what_each_picture_holds_until_it_is_gone() {
    let world = World::new();
    let bob = world.client(&world.bob);
    let new = NewItem::new(None, "Round the bill".parse().unwrap());
    let item = run(bob.create_item(&new)).unwrap().item.id;
    let key = RunKey::parse("r-0123456789ab").unwrap();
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
    };
    run(bob.report_run(&key, &report)).unwrap();
    let page = world.server.browser(&world.bob).unwrap();
    let words = format!("/ui/api/runs/{key}/words");
    page.put_file(&format!("{words}/pictures/p-1?name=cart.png"), SHOT)
        .unwrap();
    let says = json!({"key": "w-1", "text": "Put it there.", "pictures": ["p-1"]});
    page.put(&words, &says).unwrap();

    let waits = run(bob.words_waiting_for(&key)).unwrap().unwrap();
    assert_eq!(
        run(bob.take_run_words(&key)).unwrap().as_ref(),
        Some(&waits)
    );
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
