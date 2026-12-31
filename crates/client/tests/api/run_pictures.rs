//! The pictures of a run: the answer to a report names those the server lacks, and each is sent once
//! or again under its digest.

use yw_client::ClientError;
use yw_domain::commit::CommitSha;
use yw_domain::review::PrRef;
use yw_domain::run::story::{PublishedStory, Story};
use yw_domain::run::view::{After, Picture, PictureDigest, PngSize, ShownView, ViewName};
use yw_domain::run::{RunItem, RunItems, RunKey, RunReport, RunStanding, RunState};

use crate::support::{World, run};

const SHOT: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x08\0\0\0\x06";
/// The SHA-256 of [`SHOT`].
const DIGEST: &str = "4f90c5728c0726ab995bd5569992a1e29b22ab1069aa76fa5387c3143cecb5f0";

#[test]
fn a_picture_the_server_lacks_is_sent_and_sent_again_and_a_refusal_names_its_cause() {
    let world = World::new();
    let bob = world.client(&world.bob);
    let title = "Round the bill".parse().unwrap();
    let new = yw_client::api::NewItem::new(None, title);
    let item = run(bob.create_item(&new)).unwrap().item.id;
    let key = RunKey::parse("r-0123456789ab").unwrap();
    let sha256 = PictureDigest::parse(DIGEST).unwrap();
    let size = PngSize::read(SHOT).unwrap();
    let commit = CommitSha::parse("abc1234").unwrap();
    let bytes = u64::try_from(SHOT.len()).unwrap();
    let picture = Picture::new(sha256.clone(), size, bytes, commit).unwrap();
    let name = ViewName::parse("cart").unwrap();
    let view = ShownView::new(name, "The total", None, After::Picture(picture));
    let story = Story::new("Round the bill", "Cents get lost.", &[], &[]).unwrap();
    let report = |seq| RunReport {
        seq,
        standing: RunStanding {
            state: RunState::WaitingForPerson,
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
        story: Some(PublishedStory {
            story: story.clone().with_views(vec![view.clone()], ""),
            pull: PrRef::parse("acme/widgets#7").unwrap(),
            shared: true,
        }),
        pipeline: None,
        sessions: None,
        began: None,
        drift: None,
    };

    let taken = run(bob.report_run(&key, &report(1))).unwrap();
    assert_eq!(taken.wanted, std::slice::from_ref(&sha256));
    for _ in 0..2 {
        run(bob.send_run_picture(&key, &sha256, SHOT.to_vec())).unwrap();
    }
    let kept = world.server.run_picture(&world.bob, key.as_str(), &sha256);
    assert_eq!(kept.unwrap(), SHOT);
    // A server that lacks nothing says nothing of pictures, as one that knows none.
    let taken = run(bob.report_run(&key, &report(2))).unwrap();
    assert!(taken.taken && taken.wanted.is_empty(), "{taken:?}");

    let unnamed = PictureDigest::parse(&"f".repeat(64)).unwrap();
    let refused = run(bob.send_run_picture(&key, &unnamed, SHOT.to_vec()));
    assert!(
        matches!(&refused, Err(ClientError::Conflict { code, .. }) if code == "picture_not_named"),
        "{refused:?}"
    );
}
