use std::sync::mpsc;

use yw_client::api::LeadRequest;
use yw_client::server_url::ServerUrl;
use yw_client::token::Token;
use yw_client::{Client, ClientOptions};
use yw_domain::proposal::WayDigest;
use yw_domain::session::HostName;
use yw_test_server::TestServer;

use super::super::super::testing::proposed;
use super::*;

/// How long the server hears nothing of a process before another one may go on.
const SILENT: time::Duration = time::Duration::minutes(2);

/// An approved proposal, on a server that hears of it from alice.
struct Approved {
    server: TestServer,
    client: Client,
    runtime: Runtime,
    id: ProposalId,
}

impl Approved {
    fn new() -> Self {
        let server = TestServer::start().unwrap();
        let alice = server.project("acme", "alice").unwrap();
        let client = Client::new(
            ServerUrl::parse(&server.url()).unwrap(),
            Token::parse(&alice.token).unwrap(),
            ClientOptions::for_person(),
        );
        let client = client.unwrap();
        let runtime = Builder::new_current_thread().enable_all().build().unwrap();
        let proposed = serde_json::from_value(proposed()).unwrap();
        let id = runtime.block_on(async {
            let shown = client.propose(&proposed).await.unwrap().shown;
            client.approve_proposal(shown.proposal.id).await.unwrap();
            shown.proposal.id
        });
        Self {
            server,
            client,
            runtime,
            id,
        }
    }

    /// The process called `hand` begins to lead; else the code of the refusal.
    fn begin(&self, hand: &str) -> Result<(), String> {
        let lead = LeadRequest {
            hand: Hand::parse(hand).unwrap(),
            way: WayDigest::parse(&"c".repeat(64)).unwrap(),
        };
        let host = HostName::parse("alice-mac").unwrap();
        let begun = self.client.begin_publication(self.id, &lead, &host);
        let begun = self.runtime.block_on(begun);
        begun.map(|_| ()).map_err(|error| error.code().to_owned())
    }

    /// Where the signs of life go.
    fn beat(&self) -> String {
        format!("/v1/proposals/{}/publication/beat", self.id)
    }

    /// The process called `hand` gives its signs in quick order.
    fn beats(&self, hand: &str) -> Beats {
        let separate = self.client.separate(ClientOptions::default()).unwrap();
        let hand = Hand::parse(hand).unwrap();
        Beats::start(separate, self.id, hand, Duration::from_millis(20)).unwrap()
    }

    /// Waits until the server heard a sign, and began to do so after this was called.
    fn hears(&self) {
        let (heard, is_heard) = mpsc::channel();
        self.server
            .meanwhile("POST", &self.beat(), move || heard.send(()).unwrap());
        is_heard.recv_timeout(Duration::from_secs(60)).unwrap();
    }
}

#[test]
fn nobody_takes_a_publication_from_a_process_that_works_longer_than_it_may_be_silent() {
    let approved = Approved::new();
    let server = &approved.server;
    approved.begin("first").unwrap();
    server.advance(SILENT * 3 / 4);
    let beats = approved.beats("first");
    approved.hears();
    drop(beats);
    server.advance(SILENT * 3 / 4);
    let runs = Err("publication_runs".to_owned());
    assert_eq!(approved.begin("second"), runs);
    server.advance(SILENT / 4);
    assert_eq!(approved.begin("second"), Ok(()));
}

#[test]
fn a_sign_of_life_that_is_refused_for_now_is_given_again() {
    let approved = Approved::new();
    approved.begin("first").unwrap();
    let beat = approved.beat();
    approved.server.turn_away_once("POST", &beat);
    let _beats = approved.beats("first");
    approved.hears();
    approved.hears();
}
