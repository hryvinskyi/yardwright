use std::sync::mpsc;

use serde_json::json;

use yw_client::api::LeadRequest;
use yw_client::server_url::ServerUrl;
use yw_client::token::Token;
use yw_client::{Client, ClientOptions};
use yw_domain::proposal::{ProposedCandidate, WayDigest};
use yw_domain::session::HostName;
use yw_test_server::TestServer;

use super::*;

/// How long the server hears nothing of a process before another one may go on.
const SILENT: time::Duration = time::Duration::minutes(2);

fn proposed() -> ProposedCandidate {
    let commit = "a".repeat(40);
    let proposed = json!({
        "candidate": "a".repeat(64),
        "name": "release",
        "recipient": "production",
        "base": {"name": "main", "commit": "b".repeat(40)},
        "commit": commit,
        "changes": [{"name": "#12", "revision": commit, "title": "", "item": null, "adds": 1}],
        "check": {"by": ["tests"], "at": "2026-03-02T08:00:00Z", "host": "alice-mac"},
        "way": {"program": "example.deploy", "version": "2.1.0", "digest": "c".repeat(64)},
        "way_back": null,
        "by_hand": [],
    });
    serde_json::from_value(proposed).unwrap()
}

#[test]
fn nobody_takes_a_publication_from_a_process_that_works_longer_than_it_may_be_silent() {
    let server = TestServer::start().unwrap();
    let alice = server.project("acme", "alice").unwrap();
    let client = Client::new(
        ServerUrl::parse(&server.url()).unwrap(),
        Token::parse(&alice.token).unwrap(),
        ClientOptions::for_person(),
    );
    let client = client.unwrap();
    let runtime = Builder::new_current_thread().enable_all().build().unwrap();
    let approved = runtime.block_on(async {
        let shown = client.propose(&proposed()).await.unwrap().shown;
        client.approve_proposal(shown.proposal.id).await.unwrap();
        shown.proposal.id
    });
    let host = HostName::parse("alice-mac").unwrap();
    let begin = |hand: &str| {
        let lead = LeadRequest {
            hand: Hand::parse(hand).unwrap(),
            way: WayDigest::parse(&"c".repeat(64)).unwrap(),
        };
        let begun = runtime.block_on(client.begin_publication(approved, &lead, &host));
        begun.map_err(|error| error.code().to_owned())
    };
    begin("first").unwrap();
    server.advance(SILENT * 3 / 4);
    let (heard, is_heard) = mpsc::channel();
    let beat = format!("/v1/proposals/{approved}/publication/beat");
    server.meanwhile("POST", &beat, move || heard.send(()).unwrap());
    let separate = client.separate(ClientOptions::default()).unwrap();
    let hand = Hand::parse("first").unwrap();
    let beats = Beats::start(separate, approved, hand, Duration::from_millis(20)).unwrap();
    is_heard.recv_timeout(Duration::from_secs(60)).unwrap();
    drop(beats);
    server.advance(SILENT * 3 / 4);
    assert_eq!(begin("second"), Err("publication_runs".to_owned()));
    server.advance(SILENT / 4);
    assert!(begin("second").is_ok());
}
