//! A run without a pool asks for its member's claim and gives it back, and a server that knows no
//! such request.

use std::collections::BTreeMap;

use time::{Duration, OffsetDateTime};
use yw_client::api::{ClaimRequest, PassBackRequest, ReviewRequest, TakeOnRequest};
use yw_client::error::ClientError;
use yw_domain::ids::{ItemId, SessionId};
use yw_domain::review::PrRef;
use yw_domain::run::RunKey;

use crate::support::{World, client, run, session};

const RUN: &str = "r-0123456789ab";

fn key() -> RunKey {
    RunKey::parse(RUN).unwrap()
}

fn pull() -> PrRef {
    PrRef::parse("acme/api#12").unwrap()
}

#[test]
fn a_run_without_a_pool_goes_on_under_its_members_claim_and_leaves_it_theirs() {
    let world = World::new();
    let alice = world.client(&world.alice);
    run(async {
        let title = "Round the bill".parse().unwrap();
        let new = yw_client::api::NewItem::new(None, title);
        let item = alice.create_item(&new).await.unwrap().item.id;
        let request = ClaimRequest {
            session_id: session(&alice, "laptop/shell").await.session_id,
            areas: vec!["api:billing".to_owned()],
            wide: None,
            kind: None,
            branches: BTreeMap::new(),
        };
        alice.claim(item, &request).await.unwrap();
        let review = ReviewRequest {
            pr: pull(),
            more: false,
            head: None,
        };
        let given = alice.review(item, &review).await.unwrap().claim;
        world.server.advance(Duration::minutes(1));
        let take = TakeOnRequest {
            session_id: session(&alice, &format!("laptop/{RUN}")).await.session_id,
            run: key(),
            in_pool: false,
            claimed_at: given.claimed_at,
            renewed_at: given.renewed_at,
            pr: pull(),
        };
        let taken = alice.take_on_claim(item, &take).await.unwrap().claim;
        assert!(taken.renewed_at > given.renewed_at);
        assert_eq!((taken.session_id, &taken.run), (take.session_id, &None));
        assert_eq!((taken.areas, taken.review), (given.areas, given.review));
        let back = PassBackRequest {
            run: key(),
            claimed_at: given.claimed_at,
        };
        let returned = alice.pass_claim_back(item, &back).await.unwrap().claim;
        assert_eq!(returned.renewed_at, taken.renewed_at);
    });
}

#[test]
fn a_server_that_passes_no_claims_to_runs_is_older_than_this_client() {
    let url = yw_test_server::fixed_answer(
        404,
        "application/json",
        r#"{"error":{"code":"not_found","message":"There is no such route."}}"#,
    )
    .unwrap();
    let old = client(&url, "yw_token");
    let at = OffsetDateTime::UNIX_EPOCH;
    let take = TakeOnRequest {
        session_id: SessionId(7),
        run: key(),
        in_pool: true,
        claimed_at: at,
        renewed_at: at,
        pr: pull(),
    };
    let back = PassBackRequest {
        run: key(),
        claimed_at: at,
    };
    run(async {
        for error in [
            old.take_on_claim(ItemId(42), &take).await.unwrap_err(),
            old.pass_claim_back(ItemId(42), &back).await.unwrap_err(),
        ] {
            let server = url.clone();
            assert_eq!(error, ClientError::ServerTooOld { server });
        }
    });
}
