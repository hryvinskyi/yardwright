//! Replying in a conversation.

use std::sync::Arc;

use time::OffsetDateTime;

use yw_domain::event::{EventKind, MessagePosted};
use yw_domain::hot_rule::HotRuleRegistry;
use yw_domain::ids::{MessageId, ThreadId};
use yw_domain::item::SendingKey;
use yw_domain::message::{Author, Body, Importance, SessionLabel};
use yw_domain::settings::ProjectSettings;

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::named::{NamedMessage, Names};
use crate::ports::{Clock, EventNotifier, IdGen, Store};
use crate::records::{MessageRecord, SourceKey, ThreadRecord};
use crate::use_cases::no_session::{NoSessionAtWork, no_session_at_work};
use crate::use_cases::readable::readable_thread;
use crate::use_cases::writing::write_message;
use crate::work::Work;

/// The message to post.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PostMessageInput {
    /// The thread.
    pub thread: ThreadId,
    /// The label of the session writing (`web` for the browser).
    pub label: SessionLabel,
    /// The text.
    pub body: Body,
    /// How much it asks for its recipients' attention.
    pub importance: Importance,
    /// Whether each recipient is asked to acknowledge it.
    pub ack_required: bool,
}

/// The message posted, its author named, with the recipients no session of whose will show it
/// soon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PostedMessage {
    /// The message.
    pub message: NamedMessage,
    /// The members it reaches in a thread addressed to members — the thread's author and the
    /// members it names, but the caller — none of whose sessions was seen within the last hour,
    /// ordered by handle; nobody in a thread addressed to the whole project. The message is posted
    /// all the same and waits for their next session.
    pub no_session_at_work: Vec<NoSessionAtWork>,
    /// Whether an earlier sending under the same key posted the message already.
    pub existing: bool,
}

/// Posts a message to a thread the caller may read: its author, its recipients, or anyone in the
/// project for a project-addressed thread; and says which members it reaches have no session at
/// work.
pub struct PostMessage {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    ids: Arc<dyn IdGen>,
    notifier: Arc<dyn EventNotifier>,
    hot_rules: Arc<HotRuleRegistry>,
}

impl PostMessage {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            ids: deps.ids.clone(),
            notifier: deps.notifier.clone(),
            hot_rules: deps.hot_rules.clone(),
        }
    }

    /// Posts the message, answering it with its author's handle and the members it reaches who have
    /// no session at work.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] for a thread that does not
    /// exist or that the caller may not read; [`AppError::ImportanceLimited`] for a high or urgent
    /// message past the project's hourly limit; [`AppError::Store`] when the store fails.
    pub async fn execute(
        &self,
        actor: &Actor,
        input: PostMessageInput,
    ) -> Result<PostedMessage, AppError> {
        self.post(actor, input, None).await
    }

    /// Posts the message under a key of the sending, which its author gives to each message they send
    /// to the thread: the same key sent again, after an answer that was lost, answers the message it
    /// posted and changes nothing, whatever else is asked.
    ///
    /// # Errors
    /// As [`PostMessage::execute`].
    pub async fn execute_sent(
        &self,
        actor: &Actor,
        input: PostMessageInput,
        key: &SendingKey,
    ) -> Result<PostedMessage, AppError> {
        self.post(actor, input, Some(key)).await
    }

    async fn post(
        &self,
        actor: &Actor,
        input: PostMessageInput,
        key: Option<&SendingKey>,
    ) -> Result<PostedMessage, AppError> {
        actor.require_person()?;
        let now = self.clock.now();
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let thread = readable_thread(&mut work, actor, input.thread).await?;
        let settings = work.project_settings(&self.hot_rules).await?;
        let key = key.map(|key| SourceKey::of_reply(actor.member, thread.id, key));
        if let Some(key) = &key
            && let Some(message) = work.message_by_source_key(actor.project, key).await?
        {
            return answered(&mut work, &thread, message, &settings, now, true).await;
        }
        let message = MessageRecord {
            id: MessageId(self.ids.next()),
            thread: thread.id,
            author: Author::Member(actor.member),
            label: input.label,
            body: input.body,
            importance: input.importance,
            ack_required: input.ack_required,
            created_at: now,
        };
        write_message(&mut work, &message, settings.raised_per_hour(), now).await?;
        work.record(
            now,
            EventKind::MessagePosted(MessagePosted {
                thread: thread.id,
                message: message.id,
                author: Some(actor.member),
            }),
        )
        .await?;
        if let Some(key) = &key {
            work.set_message_source_key(actor.project, message.id, key)
                .await?;
        }
        let posted = answered(&mut work, &thread, message, &settings, now, false).await?;
        work.commit(&*self.notifier).await?;
        Ok(posted)
    }
}

/// What the author of `message` is answered of it.
async fn answered(
    work: &mut Work,
    thread: &ThreadRecord,
    message: MessageRecord,
    settings: &ProjectSettings,
    now: OffsetDateTime,
    existing: bool,
) -> Result<PostedMessage, AppError> {
    let names = Names::load(work).await?;
    let no_session_at_work =
        no_session_at_work(work, thread, &message, settings, &names, now).await?;
    Ok(PostedMessage {
        message: names.message(message)?,
        no_session_at_work,
        existing,
    })
}

#[cfg(test)]
mod tests {
    use yw_domain::handle::Handle;
    use yw_domain::message::Subject;

    use super::*;
    use crate::use_cases::testing::Env;
    use crate::use_cases::{
        Addressees, CreateMember, CreateMemberInput, StartThread, StartThreadInput,
    };

    fn label() -> SessionLabel {
        SessionLabel::parse("web").unwrap()
    }

    #[tokio::test]
    async fn a_reply_names_whom_it_reaches_with_no_session_seen_in_the_hour_the_author_included() {
        let env = Env::new().await;
        let started = StartThread::new(&env.deps)
            .execute(
                &env.alice.actor,
                StartThreadInput {
                    subject: Subject::parse("Billing").unwrap(),
                    to: Addressees::Members(vec![Handle::parse("bob").unwrap()]),
                    item: None,
                    label: label(),
                    body: Body::parse("Can you look?").unwrap(),
                    importance: Importance::Normal,
                    ack_required: false,
                },
            )
            .await
            .unwrap();
        let post = PostMessage::new(&env.deps);
        let reply = |body: &str| PostMessageInput {
            thread: started.thread.record.id,
            label: label(),
            body: Body::parse(body).unwrap(),
            importance: Importance::Normal,
            ack_required: false,
        };
        let named = |posted: PostedMessage| {
            posted
                .no_session_at_work
                .into_iter()
                .map(|away| (away.member.as_str().to_owned(), away.holds_live_claim))
                .collect::<Vec<_>>()
        };
        let at_once = post
            .execute(&env.bob.actor, reply("Looking."))
            .await
            .unwrap();
        assert_eq!(named(at_once), [], "alice's session registered just now");
        env.advance(time::Duration::minutes(61));
        let bobs = post.execute(&env.bob.actor, reply("Done.")).await.unwrap();
        assert_eq!(
            named(bobs),
            [("alice".to_owned(), false)],
            "the conversation's author, never the sender"
        );
        let alices = post
            .execute(&env.alice.actor, reply("Thanks."))
            .await
            .unwrap();
        assert_eq!(named(alices), [("bob".to_owned(), false)]);
    }

    #[tokio::test]
    async fn a_recipient_replies_and_an_outsider_cannot() {
        let env = Env::new().await;
        let carol = CreateMember::new(&env.deps)
            .execute(
                &env.alice.actor,
                CreateMemberInput {
                    member: crate::use_cases::testing::new_member("carol"),
                    role: yw_domain::member::Role::Member,
                },
            )
            .await
            .unwrap();
        let carol = crate::use_cases::Authenticate::new(&env.deps)
            .execute(carol.token.expose())
            .await
            .unwrap();
        let started = StartThread::new(&env.deps)
            .execute(
                &env.alice.actor,
                StartThreadInput {
                    subject: Subject::parse("Billing").unwrap(),
                    to: Addressees::Members(vec![Handle::parse("bob").unwrap()]),
                    item: None,
                    label: label(),
                    body: Body::parse("Can you look?").unwrap(),
                    importance: yw_domain::message::Importance::Normal,
                    ack_required: false,
                },
            )
            .await
            .unwrap();
        let post = PostMessage::new(&env.deps);
        let before = env.events().await.len();
        let reply = post
            .execute(
                &env.bob.actor,
                PostMessageInput {
                    thread: started.thread.record.id,
                    label: label(),
                    body: Body::parse("On it.").unwrap(),
                    importance: yw_domain::message::Importance::Normal,
                    ack_required: false,
                },
            )
            .await
            .unwrap();
        assert_eq!(
            env.kinds_after(before).await,
            [EventKind::MessagePosted(MessagePosted {
                thread: started.thread.record.id,
                message: reply.message.record.id,
                author: Some(env.bob.actor.member),
            })]
        );
        assert_eq!(reply.message.author.as_str(), "bob");
        let outsider = post
            .execute(
                &carol,
                PostMessageInput {
                    thread: started.thread.record.id,
                    label: label(),
                    body: Body::parse("Me too").unwrap(),
                    importance: yw_domain::message::Importance::Normal,
                    ack_required: false,
                },
            )
            .await
            .unwrap_err();
        assert_eq!(outsider.code(), "not_found");
        let missing = post
            .execute(
                &env.bob.actor,
                PostMessageInput {
                    thread: ThreadId(9999),
                    label: label(),
                    body: Body::parse("Hello").unwrap(),
                    importance: yw_domain::message::Importance::Normal,
                    ack_required: false,
                },
            )
            .await
            .unwrap_err();
        assert_eq!(missing.code(), "not_found");
        let integration = post
            .execute(
                &env.importer,
                PostMessageInput {
                    thread: started.thread.record.id,
                    label: label(),
                    body: Body::parse("Hello").unwrap(),
                    importance: yw_domain::message::Importance::Normal,
                    ack_required: false,
                },
            )
            .await
            .unwrap_err();
        assert_eq!(integration.code(), "forbidden");
    }

    #[tokio::test]
    async fn a_members_eleventh_raised_message_within_the_hour_is_refused_saying_when() {
        let env = crate::use_cases::testing::Env::with_settings(r#"{"raised_per_hour": 3}"#).await;
        let started = StartThread::new(&env.deps)
            .execute(
                &env.alice.actor,
                StartThreadInput {
                    subject: Subject::parse("Deploy").unwrap(),
                    to: Addressees::Members(vec![Handle::parse("bob").unwrap()]),
                    item: None,
                    label: label(),
                    body: Body::parse("Hold on.").unwrap(),
                    importance: yw_domain::message::Importance::Urgent,
                    ack_required: true,
                },
            )
            .await
            .unwrap();
        let first_at = env.now();
        let post = PostMessage::new(&env.deps);
        let reply = |importance| PostMessageInput {
            thread: started.thread.record.id,
            label: label(),
            body: Body::parse("Still holding.").unwrap(),
            importance,
            ack_required: false,
        };
        for _ in 0..2 {
            env.advance(time::Duration::minutes(10));
            post.execute(
                &env.alice.actor,
                reply(yw_domain::message::Importance::High),
            )
            .await
            .unwrap();
        }
        env.advance(time::Duration::minutes(10));
        let refused = post
            .execute(
                &env.alice.actor,
                reply(yw_domain::message::Importance::High),
            )
            .await
            .unwrap_err();
        assert_eq!(refused.code(), "importance_limited");
        let crate::AppError::ImportanceLimited(limited) = &refused else {
            panic!("{refused:?}");
        };
        assert_eq!(limited.frees_at, first_at + time::Duration::hours(1));
        post.execute(
            &env.alice.actor,
            reply(yw_domain::message::Importance::Normal),
        )
        .await
        .unwrap();
        post.execute(
            &env.bob.actor,
            reply(yw_domain::message::Importance::Urgent),
        )
        .await
        .unwrap();
        env.advance(time::Duration::minutes(31));
        post.execute(
            &env.alice.actor,
            reply(yw_domain::message::Importance::High),
        )
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn the_announcements_yw_sends_for_a_wide_claim_are_not_counted() {
        use crate::use_cases::{ClaimItem, ClaimItemInput, WideInput};
        use yw_domain::wide::WideReason;

        let env = crate::use_cases::testing::Env::with_settings(
            r#"{"raised_per_hour": 1, "areas": [{"name": "billing", "paths": ["b/**"]}, {"name": "search", "paths": ["s/**"]}]}"#,
        )
        .await;
        let claim = ClaimItem::new(&env.deps);
        for (reference, area) in [
            ("gh:acme/widgets#1", "billing"),
            ("gh:acme/widgets#2", "search"),
        ] {
            let item = env.item(reference).await;
            claim
                .execute(
                    &env.alice.actor,
                    ClaimItemInput {
                        branches: Default::default(),
                        item,
                        session: env.alice.session,
                        areas: vec![area.to_owned()],
                        wide: None,
                        kind: None,
                    },
                )
                .await
                .unwrap();
        }
        let wide = env.item("gh:acme/widgets#3").await;
        claim
            .execute(
                &env.bob.actor,
                ClaimItemInput {
                    branches: Default::default(),
                    item: wide,
                    session: env.bob.session,
                    areas: Vec::new(),
                    wide: Some(WideInput {
                        areas: vec!["billing".to_owned(), "search".to_owned()],
                        reason: WideReason::parse("Rename the client").unwrap(),
                    }),
                    kind: None,
                },
            )
            .await
            .unwrap();
        StartThread::new(&env.deps)
            .execute(
                &env.bob.actor,
                StartThreadInput {
                    subject: Subject::parse("Rename").unwrap(),
                    to: Addressees::Project,
                    item: None,
                    label: label(),
                    body: Body::parse("Heads up.").unwrap(),
                    importance: yw_domain::message::Importance::High,
                    ack_required: false,
                },
            )
            .await
            .expect("the announcements sent in bob's name did not count toward his limit");
    }
}
