use yw_client::api::TrackerLabelRequest;
use yw_client::server_url::ServerUrl;
use yw_client::token::Token;
use yw_client::{Client, ClientError, ClientOptions};
use yw_domain::tracker::LabelEvent;

#[test]
fn a_server_without_the_label_route_requires_an_upgrade() {
    let server = yw_test_server::fixed_answer(
        404,
        "application/json",
        r#"{"error":{"code":"not_found","message":"There is no such route."}}"#,
    )
    .unwrap();
    let client = Client::new(
        ServerUrl::parse(&server).unwrap(),
        Token::parse("yw_token").unwrap(),
        ClientOptions::default(),
    )
    .unwrap();
    let request = TrackerLabelRequest {
        item: 1,
        repo: "acme/widgets".to_owned(),
        number: 7,
        pr: "acme/widgets#10".to_owned(),
        checked_sha: "a".repeat(40),
        run: "run-a".to_owned(),
        event: LabelEvent::Delivered,
        event_ref: "release-1".to_owned(),
        label: "factory: delivered".to_owned(),
    };
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            assert_eq!(
                client.file_tracker_label(&request).await.unwrap_err(),
                ClientError::ServerTooOld { server }
            );
        });
}
