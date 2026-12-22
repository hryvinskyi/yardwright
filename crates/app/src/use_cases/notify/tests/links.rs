//! Linking a Telegram chat by the code a member sends the bot.

use time::{Duration, OffsetDateTime};

use yw_domain::message::{Author, Recipients};
use yw_domain::notify::{ChannelKind, link_refused_text};

use super::*;
use crate::ports::LinkUpdate;
use crate::records::{MessageRecord, ThreadRecord};
use crate::use_cases::{ChannelSet, ListThreads, ReadThread, TakeChannelLinks};

fn update(sent_at: OffsetDateTime, chat: &str, private: bool, text: &str) -> LinkUpdate {
    LinkUpdate {
        chat: ChannelAddress::parse(ChannelKind::Telegram, chat).unwrap(),
        private,
        reply_to: None,
        text: text.to_owned(),
        sent_at,
    }
}

async fn link_code(world: &World, who: &Actor) -> String {
    let set = world
        .channels()
        .set(who, ChannelKind::Telegram, None)
        .await
        .unwrap();
    let ChannelSet::LinkCode { code, bot_name, .. } = set else {
        panic!("a link code: {set:?}");
    };
    assert_eq!(bot_name, "yw_example_bot");
    code.expose().to_owned()
}

/// The replies the bot sent, each with the chat it went to.
fn replies(world: &World) -> Vec<(String, String)> {
    world
        .telegram
        .taken()
        .into_iter()
        .filter_map(|call| match call.what {
            Outgoing::Plain(text) => Some((call.to.as_str().to_owned(), text)),
            Outgoing::Notice { .. } => None,
        })
        .collect()
}

/// The conversations yw started with `who` alone, each with its messages.
async fn yw_notes(world: &World, who: &Person) -> Vec<(ThreadRecord, Vec<MessageRecord>)> {
    let alone = Recipients::Members([who.actor.member].into());
    let threads = ListThreads::new(&world.deps)
        .execute(&who.actor, None)
        .await
        .unwrap();
    let mut notes = Vec::new();
    for summary in threads {
        let thread = summary.thread.record;
        if thread.author != Author::System || thread.recipients != alone {
            continue;
        }
        let view = ReadThread::new(&world.deps)
            .execute(&who.actor, thread.id)
            .await
            .unwrap();
        let messages = view.messages.into_iter().map(|m| m.record).collect();
        notes.push((thread, messages));
    }
    notes
}

#[tokio::test]
async fn only_a_valid_code_from_a_private_chat_links_it_and_every_other_start_is_refused() {
    let world = World::new().await;
    let take = TakeChannelLinks::new(&world.deps);
    take.execute().await.unwrap();
    assert_eq!(
        world.inbox.reads(),
        0,
        "nothing is read while no link waits"
    );

    let bobs = link_code(&world, &world.env.bob.actor).await;
    world.advance(Duration::minutes(10));
    let alices = link_code(&world, &world.env.alice.actor).await;
    world.advance(Duration::minutes(5));
    world.inbox.deliver(Ok(vec![
        update(world.now(), "5151", true, &format!("/start {bobs}")),
        update(world.now(), "4242", true, "/start"),
        update(world.now(), "-100777", false, &format!("/start {alices}")),
        update(world.now(), "4242", true, "hello"),
    ]));
    take.execute().await.unwrap();
    let refused = link_refused_text();
    assert_eq!(
        replies(&world),
        [
            ("5151".to_owned(), refused.clone()),
            ("4242".to_owned(), refused.clone()),
            ("-100777".to_owned(), refused),
        ],
        "an expired code, a start with no code and a group chat are refused; other text is not answered"
    );
    assert!(
        world
            .channel(world.env.bob.actor.member, ChannelKind::Telegram)
            .await
            .is_some_and(|channel| matches!(channel.state, ChannelState::Pending { .. })),
        "an expired code links nothing"
    );

    let alices_start = update(world.now(), "4242", true, &format!("/start {alices}"));
    world.inbox.deliver(Ok(vec![alices_start.clone()]));
    take.execute().await.unwrap();
    let channel = world
        .channel(world.env.alice.actor.member, ChannelKind::Telegram)
        .await
        .unwrap();
    assert!(
        matches!(&channel.state, ChannelState::Confirmed { address, .. } if address.as_str() == "4242"),
        "the group left her code pending, and her own chat linked: {channel:?}"
    );
    let last = replies(&world).pop().unwrap();
    assert_eq!(last.0, "4242");
    assert!(
        last.1.contains("alice") && last.1.contains("widgets"),
        "{}",
        last.1
    );

    let notes = yw_notes(&world, &world.env.alice).await;
    let [(thread, messages)] = notes.as_slice() else {
        panic!("one note from yw to alice alone: {notes:?}");
    };
    let [message] = messages.as_slice() else {
        panic!("one message: {messages:?}");
    };
    assert_eq!(message.author, Author::System);
    assert_eq!(message.importance, Importance::Normal);
    let said = format!("{}\n{}", thread.subject.as_str(), message.body.as_str());
    assert!(
        said.contains("widgets") && said.contains("yw notify off telegram"),
        "the note names the project and how to remove the chat: {said}"
    );
    assert!(
        !said.contains(&alices) && !said.contains("4242"),
        "the note carries neither the code nor the chat: {said}"
    );

    world.advance(Duration::minutes(16));
    let bobs = link_code(&world, &world.env.bob.actor).await;
    let answered = replies(&world).len();
    world.inbox.deliver(Ok(vec![
        alices_start,
        update(world.now(), "5151", true, &format!("/start {bobs}")),
    ]));
    let report = take.execute().await.unwrap();
    let new_replies = replies(&world).split_off(answered);
    assert_eq!(
        new_replies
            .iter()
            .map(|(chat, _)| chat.as_str())
            .collect::<Vec<_>>(),
        ["5151"],
        "her start handed out again 16 minutes after she sent it gets no answer; bob's fresh one does"
    );
    assert!(new_replies[0].1.contains("bob"), "{new_replies:?}");
    assert_eq!(
        (report.read, report.stale, report.linked),
        (2, 1, 1),
        "{report:?}"
    );
    assert!(
        world
            .channel(world.env.alice.actor.member, ChannelKind::Telegram)
            .await
            .is_some_and(|channel| matches!(&channel.state, ChannelState::Confirmed { address, .. } if address.as_str() == "4242")),
        "her linked chat stays as it was"
    );
}

#[tokio::test]
async fn a_link_the_store_fails_to_keep_is_counted_and_the_next_one_is_still_linked() {
    let world = World::new().await;
    let bobs = link_code(&world, &world.env.bob.actor).await;
    let alices = link_code(&world, &world.env.alice.actor).await;
    world.inbox.deliver(Ok(vec![
        update(world.now(), "5151", true, &format!("/start {bobs}")),
        update(world.now(), "4242", true, &format!("/start {alices}")),
    ]));
    world.env.fakes.store.fail_next_commit();

    let report = TakeChannelLinks::new(&world.deps).execute().await.unwrap();

    assert_eq!((report.linked, report.failed), (1, 1), "{report:?}");
    assert!(
        world
            .channel(world.env.bob.actor.member, ChannelKind::Telegram)
            .await
            .is_some_and(|channel| matches!(channel.state, ChannelState::Pending { .. })),
        "the failed link keeps its code pending"
    );
    assert!(
        world
            .channel(world.env.alice.actor.member, ChannelKind::Telegram)
            .await
            .is_some_and(|channel| matches!(channel.state, ChannelState::Confirmed { .. })),
        "the next code is linked"
    );
    assert_eq!(
        replies(&world)
            .into_iter()
            .map(|(chat, _)| chat)
            .collect::<Vec<_>>(),
        ["4242"],
        "only the linked chat is answered"
    );
    assert!(
        yw_notes(&world, &world.env.bob).await.is_empty(),
        "nothing tells bob of a link that was not kept"
    );
}
