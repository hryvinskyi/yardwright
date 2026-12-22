//! The Telegram channel: the message it sends, how it reports each answer, and the messages its
//! bot reads.

use serde_json::Value;
use time::macros::datetime;
use yw_app::ports::{
    ChannelSender, FailureReason, InboxUpdate, LinkInbox, LinkUpdate, SendFailure,
};
use yw_app::records::BotMessage;
use yw_domain::notify::{ChannelAddress, ChannelKind, SendFailureKind};
use yw_fake_endpoints::{FakeHttp, HttpAnswer, HttpRequest, base_url, silent, unreachable};
use yw_notify::{Secret, TelegramBot};

use crate::support::{BASE, PATH, notice, notice_of, within_request_limit};

const TOKEN: &str = "123456789:AAmadeUpTokenForTestsOnly_abcdefghij";

fn chat() -> ChannelAddress {
    ChannelAddress::parse(ChannelKind::Telegram, "4242").expect("a chat id")
}

fn bot(api: &str) -> TelegramBot {
    TelegramBot::new(api, Secret::new(TOKEN), "yw_example_bot".to_owned()).expect("a bot")
}

fn ok() -> HttpAnswer {
    HttpAnswer::new(200, r#"{"ok":true,"result":{}}"#)
}

#[tokio::test]
async fn a_notice_is_sent_as_plain_text_to_the_chat_with_the_token_in_the_path() {
    let telegram = FakeHttp::start(ok()).expect("an endpoint");

    let sent = bot(&telegram.url())
        .sender()
        .send(&chat(), &notice("<b>billing</b> & co"))
        .await;

    assert_eq!(sent, Ok(()));
    let requests = telegram.requests();
    assert_eq!(requests.len(), 1);
    let request = &requests[0];
    assert_eq!(request.method, "POST");
    assert_eq!(request.path, format!("/bot{TOKEN}/sendMessage"));
    let body: Value = serde_json::from_slice(&request.body).expect("a JSON body");
    assert_eq!(body["chat_id"], 4242);
    assert_eq!(body["link_preview_options"]["is_disabled"], true);
    assert!(body.get("parse_mode").is_none(), "{body}");
    let text = body["text"].as_str().expect("a text");
    assert!(text.contains("<b>billing</b> & co"), "{text}");
    assert!(text.contains(&format!("{BASE}{PATH}")), "{text}");
}

#[tokio::test]
async fn a_notice_of_twenty_long_subjects_arrives_as_one_text_telegram_accepts() {
    let telegram = FakeHttp::start(ok()).expect("an endpoint");

    let sent = bot(&telegram.url())
        .sender()
        .send(&chat(), &notice_of(20, &"s".repeat(200)))
        .await;

    assert_eq!(sent, Ok(()));
    let requests = telegram.requests();
    assert_eq!(requests.len(), 1);
    let body: Value = serde_json::from_slice(&requests[0].body).expect("a JSON body");
    let text = body["text"].as_str().expect("a text");
    assert!(
        text.chars().count() <= 4096,
        "{} characters",
        text.chars().count()
    );
}

#[tokio::test]
async fn each_answer_of_telegram_is_reported_as_transient_permanent_or_address_gone() {
    let gone = Err(SendFailure {
        kind: SendFailureKind::AddressGone,
        reason: FailureReason::UnknownAddress,
    });
    let refusal = |status: u16, description: &str| {
        format!(r#"{{"ok":false,"error_code":{status},"description":"{description}"}}"#)
    };
    let rows = [
        (
            429,
            refusal(429, "Too Many Requests: retry after 5"),
            Err(SendFailure {
                kind: SendFailureKind::Transient,
                reason: FailureReason::Http429,
            }),
        ),
        (
            502,
            String::new(),
            Err(SendFailure {
                kind: SendFailureKind::Transient,
                reason: FailureReason::Http5xx,
            }),
        ),
        (
            401,
            refusal(401, "Unauthorized"),
            Err(SendFailure {
                kind: SendFailureKind::Permanent,
                reason: FailureReason::Credentials,
            }),
        ),
        // the member blocked the bot, or left the chat
        (
            403,
            refusal(403, "Forbidden: bot was blocked by the user"),
            gone,
        ),
        (400, refusal(400, "Bad Request: chat not found"), gone),
        // any other bad request is given up, and the channel stays
        (
            400,
            refusal(400, "Bad Request: message is too long"),
            Err(SendFailure {
                kind: SendFailureKind::Permanent,
                reason: FailureReason::Http4xx,
            }),
        ),
    ];
    for (status, body, expected) in rows {
        let telegram = FakeHttp::start(HttpAnswer::new(status, &body)).expect("an endpoint");

        let sent = bot(&telegram.url())
            .sender()
            .send(&chat(), &notice("billing"))
            .await;

        assert_eq!(sent, expected, "{status} {body}");
        assert!(!format!("{sent:?}").contains(TOKEN), "{sent:?}");
    }
}

#[tokio::test]
async fn telegram_that_never_answers_is_a_transient_timeout_that_names_no_token() {
    let api = base_url(silent().expect("a silent endpoint"));

    let sent = within_request_limit(bot(&api).sender().send(&chat(), &notice("billing"))).await;

    assert_eq!(
        sent,
        Err(SendFailure {
            kind: SendFailureKind::Transient,
            reason: FailureReason::Timeout,
        })
    );
    assert!(!format!("{sent:?}").contains(TOKEN), "{sent:?}");
}

#[tokio::test]
async fn telegram_that_refuses_the_connection_is_a_transient_refusal_that_names_no_token() {
    let api = base_url(unreachable().expect("an unused address"));

    let sent = bot(&api).sender().send(&chat(), &notice("billing")).await;

    assert_eq!(
        sent,
        Err(SendFailure {
            kind: SendFailureKind::Transient,
            reason: FailureReason::Refused,
        })
    );
    assert!(!format!("{sent:?}").contains(TOKEN), "{sent:?}");
}

fn batch(updates: &str) -> HttpAnswer {
    HttpAnswer::new(200, &format!(r#"{{"ok":true,"result":[{updates}]}}"#))
}

fn offset_of(request: &HttpRequest) -> Value {
    let asked: Value = serde_json::from_slice(&request.body).expect("a JSON body");
    asked["offset"].clone()
}

#[tokio::test]
async fn the_inbox_repeats_a_page_until_the_application_acknowledges_it() {
    let telegram = FakeHttp::start(batch("")).expect("an endpoint");
    let page = batch(
        r#"{"update_id":10,"message":{"date":1772442000,"chat":{"id":4242,"type":"private"},"text":"/start ABCDEFGHJK"}},
           {"update_id":11,"message":{"date":1772442060,"chat":{"id":-1001234,"type":"supergroup"},"text":"/start KLMNPQRSTU"}},
           {"update_id":12,"message":{"date":1772442120,"chat":{"id":4242,"type":"private"}}},
           {"update_id":13,"message":{"date":1772442180,"text":"No usable chat"}}"#,
    );
    telegram.then_answer(page.clone());
    telegram.then_answer(page);
    let inbox = bot(&telegram.url()).inbox();

    let first = inbox.updates().await.unwrap();
    let repeated = inbox.updates().await.unwrap();
    assert_eq!(first, repeated);
    assert_eq!(
        first,
        [
            InboxUpdate {
                position: 10,
                message: Some(LinkUpdate {
                    chat: chat(),
                    private: true,
                    text: "/start ABCDEFGHJK".to_owned(),
                    reply_to: None,
                    sent_at: datetime!(2026-03-02 09:00:00 UTC),
                }),
            },
            InboxUpdate {
                position: 11,
                message: Some(LinkUpdate {
                    chat: ChannelAddress::parse(ChannelKind::Telegram, "-1001234").unwrap(),
                    private: false,
                    text: "/start KLMNPQRSTU".to_owned(),
                    reply_to: None,
                    sent_at: datetime!(2026-03-02 09:01:00 UTC),
                }),
            },
            InboxUpdate {
                position: 12,
                message: None
            },
            InboxUpdate {
                position: 13,
                message: None
            },
        ]
    );
    assert_eq!(
        telegram
            .requests()
            .iter()
            .map(offset_of)
            .collect::<Vec<_>>(),
        [0, 0]
    );

    // Confirm only the first item, leaving the rest available to read again.
    inbox.acknowledge(10).await.unwrap();
    let requests = telegram.requests();
    assert_eq!(
        requests.iter().map(offset_of).collect::<Vec<_>>(),
        [0, 0, 11]
    );
    assert!(
        requests
            .iter()
            .all(|request| request.path == format!("/bot{TOKEN}/getUpdates"))
    );

    let asked: Value = serde_json::from_slice(&requests[2].body).unwrap();
    assert_eq!(asked["timeout"], 0);
    assert_eq!(asked["allowed_updates"], serde_json::json!(["message"]));
}

#[tokio::test]
async fn a_failed_acknowledgement_is_repeated_on_the_next_read() {
    let telegram = FakeHttp::start(batch("")).expect("an endpoint");
    telegram.then_answer(batch(
        r#"{"update_id":10,"message":{"date":1772442000,"chat":{"id":4242,"type":"private"},"text":"first"}}"#,
    ));
    telegram.then_answer(HttpAnswer::new(502, ""));
    telegram.then_answer(batch(
        r#"{"update_id":11,"message":{"date":1772442001,"chat":{"id":4242,"type":"private"},"text":"next"}}"#,
    ));
    let inbox = bot(&telegram.url()).inbox();

    assert_eq!(inbox.updates().await.unwrap()[0].position, 10);
    assert_eq!(
        inbox.acknowledge(10).await,
        Err(SendFailure {
            kind: SendFailureKind::Transient,
            reason: FailureReason::Http5xx,
        })
    );
    assert_eq!(inbox.updates().await.unwrap()[0].position, 11);
    assert_eq!(
        telegram
            .requests()
            .iter()
            .map(offset_of)
            .collect::<Vec<_>>(),
        [0, 11, 11]
    );
}

#[tokio::test]
async fn a_failed_read_of_the_inbox_is_reported_and_not_taken_for_no_messages() {
    let telegram = FakeHttp::start(HttpAnswer::new(502, "")).expect("an endpoint");

    let read = bot(&telegram.url()).inbox().updates().await;

    assert_eq!(
        read,
        Err(SendFailure {
            kind: SendFailureKind::Transient,
            reason: FailureReason::Http5xx,
        })
    );
}

#[tokio::test]
async fn a_question_requests_a_reply_and_returns_the_message_it_became() {
    let telegram = FakeHttp::start(HttpAnswer::new(
        200,
        r#"{"ok":true,"result":{"from":{"id":5050,"is_bot":true},"message_id":51,"chat":{"id":4242,"type":"private"}}}"#,
    ))
    .expect("an endpoint");

    let sent = bot(&telegram.url())
        .sender()
        .send_question(&chat(), &notice("Which rate?"))
        .await;

    assert_eq!(sent, Ok(Some(BotMessage { bot: 5050, id: 51 })));
    let requests = telegram.requests();
    assert_eq!(requests.len(), 1);
    let body: Value = serde_json::from_slice(&requests[0].body).unwrap();
    assert_eq!(body["reply_markup"]["force_reply"], true);
    assert_eq!(body["chat_id"], 4242);
}

#[tokio::test]
async fn a_question_is_sent_only_when_its_bot_message_and_private_chat_are_known() {
    for reply in [
        r#"{"ok":true,"result":{"chat":{"id":4242,"type":"private"}}}"#,
        r#"{"ok":true,"result":{"message_id":51,"chat":{"id":4242,"type":"private"}}}"#,
        r#"{"ok":true,"result":{"from":{"id":5050,"is_bot":true},"message_id":0,"chat":{"id":4242,"type":"private"}}}"#,
        r#"{"ok":true,"result":{"from":{"id":5050,"is_bot":true},"message_id":-2,"chat":{"id":4242,"type":"private"}}}"#,
        r#"{"ok":true,"result":{"from":{"id":5050,"is_bot":true},"message_id":51,"chat":{"id":9999,"type":"private"}}}"#,
        r#"{"ok":true,"result":{"from":{"id":5050,"is_bot":true},"message_id":51,"chat":{"id":4242,"type":"group"}}}"#,
        r#"{"ok":false,"result":{"from":{"id":5050,"is_bot":true},"message_id":51,"chat":{"id":4242,"type":"private"}}}"#,
    ] {
        let telegram = FakeHttp::start(HttpAnswer::new(200, reply)).expect("an endpoint");
        let sent = bot(&telegram.url())
            .sender()
            .send_question(&chat(), &notice("Which rate?"))
            .await;
        assert_eq!(
            sent,
            Err(SendFailure {
                kind: SendFailureKind::Permanent,
                reason: FailureReason::Refused,
            }),
            "{reply}"
        );
    }
}

#[tokio::test]
async fn only_a_direct_private_reply_from_the_user_to_a_bot_message_carries_its_id() {
    use serde_json::json;

    let direct = json!({
        "message_id": 60,
        "chat": {"id": 4242, "type": "private"},
        "from": {"id": 4242, "is_bot": false},
        "date": 1772442000,
        "text": "Zero.",
        "reply_to_message": {
            "message_id": 51,
            "chat": {"id": 4242, "type": "private"},
            "from": {"id": 5050, "is_bot": true},
        },
    });
    let cases = [
        ("/chat/type", json!("group")),
        ("/from/id", json!(5151)),
        ("/from/is_bot", json!(true)),
        ("/from", Value::Null),
        ("/reply_to_message/from/is_bot", json!(false)),
        ("/reply_to_message/chat/id", json!(5151)),
        ("/reply_to_message/message_id", json!(0)),
        ("/reply_to_message/message_id", json!(-2)),
        ("/reply_to_message", Value::Null),
    ];
    let mut forwarded = direct.clone();
    forwarded["forward_origin"] = json!({"type": "user", "date": 1772441920});
    let mut legacy_forwarded = direct.clone();
    legacy_forwarded["forward_date"] = json!(1772441920);
    let messages = std::iter::once(direct.clone())
        .chain(cases.into_iter().map(|(field, data)| {
            let mut item = direct.clone();
            *item.pointer_mut(field).unwrap() = data;
            item
        }))
        .chain([forwarded, legacy_forwarded]);
    let telegram = FakeHttp::start(batch("")).expect("an endpoint");
    let updates: Vec<_> = (10..)
        .zip(messages)
        .map(|(update_id, message)| json!({"update_id": update_id, "message": message}))
        .collect();
    telegram.then_answer(HttpAnswer::new(
        200,
        &json!({"ok": true, "result": updates}).to_string(),
    ));
    let got = bot(&telegram.url()).inbox().updates().await.unwrap();

    assert_eq!(got.len(), updates.len());
    assert_eq!(
        got[0].message.as_ref().unwrap().reply_to,
        Some(BotMessage { bot: 5050, id: 51 })
    );
    assert!(
        got[1..]
            .iter()
            .all(|update| update.message.as_ref().unwrap().reply_to.is_none())
    );
}
