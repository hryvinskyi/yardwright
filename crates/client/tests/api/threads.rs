//! Conversations, the event log, and the event stream as it grows.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::time::Duration;

use futures_util::{Stream, StreamExt};

use yw_client::ClientError;
use yw_client::api::{
    Followed, InboxRequest, NewItem, NoSessionAtWork, PostMessage, ReadTogether, Recipients,
    StartThread, UnreadConversations,
};
use yw_domain::event::EventKind;
use yw_domain::ids::EventId;
use yw_domain::message::Importance;

use crate::support::{World, client, run};

fn start(to: Recipients, body: &str) -> StartThread {
    StartThread {
        subject: "Billing rates".parse().unwrap(),
        to,
        item: None,
        label: "laptop/cli".parse().unwrap(),
        body: body.parse().unwrap(),
        importance: Importance::Normal,
        ack_required: false,
    }
}

/// What the stream tells next, within ten seconds.
async fn next(
    stream: &mut (impl Stream<Item = Result<Followed, ClientError>> + Unpin),
) -> Followed {
    tokio::time::timeout(Duration::from_secs(10), stream.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap()
}

const UNREAD: InboxRequest = InboxRequest {
    unread: true,
    unacked: false,
    deliverable: false,
};

#[test]
fn a_thread_is_started_answered_read_and_marked() {
    let world = World::new();
    let alice = world.client(&world.alice);
    let bob = world.client(&world.bob);
    run(async {
        let started = alice
            .start_thread(&start(
                Recipients::Members(vec!["bob".parse().unwrap()]),
                "Can you look?\nLine two — ünïcode.",
            ))
            .await
            .unwrap();
        assert_eq!(started.thread.to.len(), 1);
        assert!(!started.thread.to_project);
        let inbox = bob.inbox(UNREAD).await.unwrap();
        assert_eq!(inbox.threads.len(), 1);
        assert_eq!(inbox.threads[0].unread, 1);
        assert_eq!(inbox.threads[0].unread_from_people, Some(1));
        assert_eq!(inbox.threads[0].unread_from_dibs, Some(0));
        assert_eq!(
            inbox.threads[0].last_unread_from,
            Some("alice".parse().unwrap())
        );
        assert_eq!(
            inbox.unread_conversations,
            Some(UnreadConversations {
                from_people: 1,
                from_dibs: 0,
            })
        );
        let posted = bob
            .post_message(
                started.thread.id,
                &PostMessage {
                    label: "desktop/cli".parse().unwrap(),
                    body: "On it.".parse().unwrap(),
                    importance: Importance::Normal,
                    ack_required: false,
                },
            )
            .await
            .unwrap();
        assert_eq!(posted.message.author.as_str(), "bob");
        let detail = bob.thread(started.thread.id).await.unwrap();
        assert_eq!(detail.messages.len(), 2);
        assert_eq!(
            detail.messages[0].body.as_str(),
            "Can you look?\nLine two — ünïcode."
        );
        assert_eq!(
            bob.mark_read(started.thread.id).await.unwrap().newly_read,
            1
        );
        assert!(bob.inbox(UNREAD).await.unwrap().threads.is_empty());
        assert_eq!(bob.threads(None).await.unwrap().threads.len(), 1);

        let project = alice
            .start_thread(&start(Recipients::Project, "Everyone: deploy at noon."))
            .await
            .unwrap();
        assert!(project.thread.to_project);

        let empty = alice
            .start_thread(&start(Recipients::Members(Vec::new()), "nobody"))
            .await
            .unwrap_err();
        assert_eq!(empty.code(), "no_recipients");
    });
}

#[test]
fn a_send_names_whom_no_session_will_show_it_and_messages_are_read_together() {
    let world = World::new();
    let alice = world.client(&world.alice);
    let bob = world.client(&world.bob);
    run(async {
        let item = alice
            .create_item(&NewItem::new(None, "Rounding".parse().unwrap()))
            .await
            .unwrap()
            .item
            .id;
        let started = alice
            .start_thread(&StartThread {
                item: Some(item),
                ..start(
                    Recipients::Members(vec!["bob".parse().unwrap()]),
                    "Can you look?",
                )
            })
            .await
            .unwrap();
        assert_eq!(
            started.no_session_at_work,
            [NoSessionAtWork {
                member: "bob".parse().unwrap(),
                holds_live_claim: false,
            }]
        );
        alice
            .start_thread(&start(
                Recipients::Members(vec!["bob".parse().unwrap()]),
                "About nothing.",
            ))
            .await
            .unwrap();
        assert_eq!(
            bob.mark_read_together(ReadTogether::FromDibs)
                .await
                .unwrap()
                .newly_read,
            0,
            "yw wrote nothing"
        );
        assert_eq!(
            bob.mark_read_together(ReadTogether::Item(item))
                .await
                .unwrap()
                .newly_read,
            1
        );
        let inbox = bob.inbox(UNREAD).await.unwrap();
        assert_eq!(inbox.threads.len(), 1, "the conversation about no item");
        let unknown = bob
            .mark_read_together(ReadTogether::Item(yw_domain::ids::ItemId(9999)))
            .await
            .unwrap_err();
        assert_eq!(unknown.code(), "not_found");
    });
}

#[test]
fn a_message_that_asks_is_acked_once_and_its_author_sees_it() {
    let world = World::new();
    let alice = world.client(&world.alice);
    let bob = world.client(&world.bob);
    run(async {
        let started = alice
            .start_thread(&StartThread {
                importance: Importance::Urgent,
                ack_required: true,
                ..start(
                    Recipients::Members(vec!["bob".parse().unwrap()]),
                    "Do not deploy.",
                )
            })
            .await
            .unwrap();
        assert_eq!(started.message.importance, Importance::Urgent);
        assert!(started.message.ack_required);
        let asked = InboxRequest {
            unread: false,
            unacked: true,
            deliverable: false,
        };
        let inbox = bob.inbox(asked).await.unwrap();
        assert_eq!(inbox.unacked.len(), 1);
        assert_eq!(inbox.unacked[0].message.id, started.message.id);
        assert_eq!(inbox.threads[0].awaiting_ack, 1);
        assert_eq!(inbox.threads[0].importance, Importance::Urgent);
        assert!(
            bob.inbox(UNREAD).await.unwrap().unacked.is_empty(),
            "not listed unless asked for"
        );
        let detail = bob.thread(started.thread.id).await.unwrap();
        let acks = detail.messages[0].acks.as_ref().unwrap();
        assert_eq!((acks[0].member.as_str(), acks[0].acked_at), ("bob", None));
        let acked = bob.ack(started.message.id).await.unwrap();
        assert_eq!(acked.ack.member.as_str(), "bob");
        assert_eq!(acked.ack.thread, started.thread.id);
        assert!(acked.created);
        let again = bob.ack(started.message.id).await.unwrap();
        assert!(!again.created);
        assert_eq!(again.ack, acked.ack);
        assert_eq!(
            alice.ack(started.message.id).await.unwrap_err().code(),
            "not_a_recipient"
        );
        let status = alice.message_status(started.message.id).await.unwrap();
        assert_eq!(status.recipients.len(), 1);
        assert_eq!(status.recipients[0].acked_at, Some(acked.ack.at));
        assert_eq!(
            bob.message_status(started.message.id)
                .await
                .unwrap_err()
                .code(),
            "not_author"
        );
        assert!(bob.inbox(asked).await.unwrap().unacked.is_empty());
    });
}

#[test]
fn the_log_is_read_page_by_page() {
    let world = World::new();
    let alice = world.client(&world.alice);
    run(async {
        let first = alice.events(None, Some(1)).await.unwrap();
        assert_eq!(first.events.len(), 1);
        let rest = alice.events(first.next, None).await.unwrap();
        assert!(
            rest.events
                .iter()
                .all(|event| event.id > first.events[0].id)
        );
    });
}

#[test]
fn the_stream_delivers_a_message_as_it_is_posted() {
    let world = World::new();
    let alice = world.client(&world.alice);
    let bob = world.client(&world.bob);
    run(async {
        let latest = alice.events(None, None).await.unwrap().next;
        let mut stream = Box::pin(bob.events_stream(latest));
        let started = alice
            .start_thread(&start(
                Recipients::Members(vec!["bob".parse().unwrap()]),
                "Ping",
            ))
            .await
            .unwrap();
        let mut seen = Vec::new();
        while !seen
            .iter()
            .any(|event: &yw_client::api::Event| matches!(event.kind, EventKind::MessagePosted(_)))
        {
            match next(&mut stream).await {
                Followed::Event(event) => seen.push(*event),
                Followed::FromHere => panic!("a stream with an event to go on from begins there"),
            }
        }
        let posted = seen
            .iter()
            .find(|event| matches!(event.kind, EventKind::MessagePosted(_)))
            .unwrap();
        let message = posted.message.as_ref().unwrap();
        assert_eq!(message.thread, started.thread.id);
        assert_eq!(message.body.as_str(), "Ping");
        assert_eq!(posted.members.values().next().unwrap().as_str(), "alice");
    });
}

#[test]
fn a_stream_with_no_event_to_go_on_from_says_that_it_begins_here_each_time_it_opens() {
    let world = World::new();
    let bob = world.client(&world.bob);
    run(async {
        let mut stream = Box::pin(bob.events_stream(None));
        assert_eq!(next(&mut stream).await, Followed::FromHere);
        std::thread::scope(|restart| {
            restart.spawn(|| {
                world.server.stop();
                world.server.start_again().unwrap();
            });
        });
        assert_eq!(next(&mut stream).await, Followed::FromHere);
    });
}

#[test]
fn a_stream_passes_over_an_event_of_a_newer_server_and_goes_on() {
    let events = [
        r#"{"id":7,"at":"2026-03-02T09:00:00Z","kind":"told_by_a_newer_server","payload":{"to":"new"},"members":{}}"#,
        r#"{"id":8,"at":"2026-03-02T09:00:00Z","kind":"message_posted","payload":{"thread":4,"message":5,"author":7},"members":{}}"#,
    ];
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        let (mut connection, _) = listener.accept().unwrap();
        let mut asked = [0_u8; 4096];
        assert_ne!(connection.read(&mut asked).unwrap(), 0);
        let head = "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\n\r\n";
        let told = events.map(|event| format!("data: {event}\n\n")).concat();
        connection
            .write_all(format!("{head}{told}").as_bytes())
            .unwrap();
        connection
    });
    run(async {
        let mut stream = Box::pin(client(&url, "yw_token").events_stream(Some(EventId(6))));
        let Followed::Event(event) = next(&mut stream).await else {
            panic!("a stream with an event to go on from begins there");
        };
        assert_eq!(event.id, EventId(8));
        assert!(matches!(event.kind, EventKind::MessagePosted(_)));
    });
    drop(server.join().unwrap());
}

#[test]
fn a_stream_whose_server_restarts_goes_on_after_the_last_event_it_gave() {
    let world = World::new();
    let bob = world.client(&world.bob);
    let post = |body: &str| {
        let to_bob = world
            .server
            .message(&world.alice, "bob", "Main", body, Importance::Normal);
        to_bob.unwrap();
    };
    run(async {
        let mut stream = Box::pin(bob.events_stream(None));
        assert_eq!(next(&mut stream).await, Followed::FromHere);
        std::thread::scope(|threads| {
            threads.spawn(|| post("Before it stopped"));
        });
        let mut given = Vec::new();
        for (body, then) in [("Before it stopped", true), ("While it was down", false)] {
            loop {
                let Followed::Event(event) = next(&mut stream).await else {
                    panic!("a stream that gave an event goes on from there");
                };
                given.push(event.id);
                if event
                    .message
                    .is_some_and(|message| message.body.as_str() == body)
                {
                    break;
                }
            }
            if then {
                std::thread::scope(|restart| {
                    restart.spawn(|| {
                        world.server.stop();
                        post("While it was down");
                        world.server.start_again().unwrap();
                    });
                });
            }
        }
        assert!(
            given.is_sorted_by(|before, after| before < after),
            "{given:?}"
        );
    });
}

#[test]
fn a_stream_refused_its_token_ends_with_the_refusal() {
    let world = World::new();
    let stranger = crate::support::client(&world.server.url(), "yw_not_a_member_token_at_all_x");
    run(async {
        let mut stream = Box::pin(stranger.events_stream(None));
        let first = tokio::time::timeout(Duration::from_secs(10), stream.next())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(first.unwrap_err().code(), "unauthorized");
        assert!(stream.next().await.is_none());
    });
}

#[test]
fn a_stream_resumed_after_an_event_replays_what_followed_it() {
    let world = World::new();
    let alice = world.client(&world.alice);
    let bob = world.client(&world.bob);
    run(async {
        let before = alice.events(None, None).await.unwrap().next;
        alice
            .start_thread(&start(
                Recipients::Members(vec!["bob".parse().unwrap()]),
                "Sent while bob was away",
            ))
            .await
            .unwrap();
        let mut stream = Box::pin(bob.events_stream(before));
        let Followed::Event(first) = next(&mut stream).await else {
            panic!("a stream with an event to go on from begins there");
        };
        assert!(first.id > before.unwrap());
        assert!(
            matches!(first.kind, EventKind::ThreadStarted(_)),
            "{first:?}"
        );
    });
}

#[test]
fn a_pressing_message_is_listed_for_delivery_and_claimed_by_one_session() {
    let world = World::new();
    let alice = world.client(&world.alice);
    let bob = world.client(&world.bob);
    run(async {
        let started = alice
            .start_thread(&StartThread {
                importance: Importance::Urgent,
                ..start(
                    Recipients::Members(vec!["bob".parse().unwrap()]),
                    "Hold every deploy.",
                )
            })
            .await
            .unwrap();
        let asked = InboxRequest {
            unread: true,
            unacked: true,
            deliverable: true,
        };
        let inbox = bob.inbox(asked).await.unwrap();
        assert_eq!(inbox.deliverable.len(), 1);
        assert_eq!(inbox.deliverable[0].message.id, started.message.id);
        assert!(!inbox.deliverable[0].awaiting_ack);
        let first = crate::support::session(&bob, "laptop/hook-1").await;
        let second = crate::support::session(&bob, "laptop/hook-2").await;
        let won = bob
            .deliver_message(started.message.id, first.session_id)
            .await
            .unwrap();
        assert_eq!(won.delivery.session_id, first.session_id);
        let lost = bob
            .deliver_message(started.message.id, second.session_id)
            .await
            .unwrap_err();
        assert_eq!(lost.code(), "delivered");
        assert!(bob.inbox(asked).await.unwrap().deliverable.is_empty());
        let gone = bob
            .deliver_offer(
                &"deploy:prod".parse().unwrap(),
                time::OffsetDateTime::UNIX_EPOCH,
                first.session_id,
            )
            .await
            .unwrap_err();
        assert_eq!(gone.code(), "offer_gone");
    });
}
