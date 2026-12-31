//! A project whose members have outside channels: a recording Slack and Telegram channel, the
//! Telegram bot's scripted inbox and a public address, over the fakes of every other port.

mod channels;
mod escalations;
mod lifecycle;
mod links;
mod questions;
mod seen;
mod sending;

use std::sync::Arc;

use time::{Duration, OffsetDateTime};

use yw_domain::handle::Handle;
use yw_domain::ids::{MemberId, MessageId, NotificationId, ThreadId};
use yw_domain::member::Role;
use yw_domain::message::{Body, Importance, SessionLabel, Subject};
use yw_domain::notify::{ChannelAddress, ChannelKind, NoticeText, NotifySubject, SendFailureKind};

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::fakes::{RecordingSender, ScriptedInbox};
use crate::ports::{ChannelRegistry, ChannelSender, FailureReason, Outgoing, SendFailure};
use crate::public_url::PublicUrl;
use crate::records::{
    ChannelRecord, ChannelState, NotificationRecord, NotificationState, SendRecord,
};
use crate::use_cases::testing::{Env, Person, new_member, session};
use crate::use_cases::{
    Addressees, Authenticate, CreateMember, CreateMemberInput, SendNotifications, StartThread,
    StartThreadInput, TickNotifications,
};

/// The address every notice links below.
pub(super) const BASE: &str = "https://yw.example.com";

/// The project of the use cases' tests, with outside channels.
pub(super) struct World {
    pub(super) env: Env,
    pub(super) deps: Dependencies,
    pub(super) slack: Arc<RecordingSender>,
    pub(super) telegram: Arc<RecordingSender>,
    pub(super) inbox: Arc<ScriptedInbox>,
}

impl World {
    /// The standard project, with Slack and Telegram on and no email.
    pub(super) async fn new() -> Self {
        Self::over(Env::new().await)
    }

    /// The project under these settings, with Slack and Telegram on and no email.
    pub(super) async fn with_settings(json: &str) -> Self {
        Self::over(Env::with_settings(json).await)
    }

    fn over(env: Env) -> Self {
        let slack = Arc::new(RecordingSender::new(ChannelKind::Slack));
        let telegram = Arc::new(RecordingSender::new(ChannelKind::Telegram));
        let inbox = Arc::new(ScriptedInbox::new("yw_example_bot"));
        let senders: [Arc<dyn ChannelSender>; 2] = [slack.clone(), telegram.clone()];
        let deps = Dependencies {
            channels: Arc::new(ChannelRegistry::new(senders)),
            link_inbox: Some(inbox.clone()),
            public_url: Some(PublicUrl::parse(BASE).unwrap()),
            ..env.deps.clone()
        };
        Self {
            env,
            deps,
            slack,
            telegram,
            inbox,
        }
    }

    pub(super) fn now(&self) -> OffsetDateTime {
        self.env.now()
    }

    pub(super) fn advance(&self, by: Duration) {
        self.env.advance(by);
    }

    /// One sweep, which must sweep every project.
    pub(super) async fn tick(&self) -> crate::use_cases::NotifySweep {
        let sweep = TickNotifications::new(&self.deps).execute().await.unwrap();
        assert!(sweep.failed.is_empty(), "{:?}", sweep.failed);
        sweep
    }

    /// One pass of the sender, which must fail in no project.
    pub(super) async fn send(&self) -> crate::use_cases::SendReport {
        let report = SendNotifications::new(&self.deps).execute().await.unwrap();
        assert!(report.failed.is_empty(), "{:?}", report.failed);
        report
    }

    /// A sweep, then a pass of the sender.
    pub(super) async fn pass(&self) {
        self.tick().await;
        self.send().await;
    }

    /// Gives `member` a confirmed channel of `kind` at `address`, confirmed now.
    pub(super) async fn confirmed(&self, member: MemberId, kind: ChannelKind, address: &str) {
        let now = self.now();
        let mut tx = self.deps.store.begin().await.unwrap();
        tx.put_channel(
            self.env.project,
            &ChannelRecord {
                member,
                kind,
                state: ChannelState::Confirmed {
                    address: ChannelAddress::parse(kind, address).unwrap(),
                    at: now,
                    signs_in: false,
                },
                created_at: now,
            },
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    /// `from` starts a conversation with the member `to`, its first message of this importance
    /// asking for an acknowledgement. Answers the conversation and the message.
    pub(super) async fn message(
        &self,
        from: &Person,
        to: &str,
        subject: &str,
        importance: Importance,
    ) -> (ThreadId, MessageId) {
        let started = StartThread::new(&self.deps)
            .execute(
                &from.actor,
                StartThreadInput {
                    subject: Subject::parse(subject).unwrap(),
                    to: Addressees::Members(vec![Handle::parse(to).unwrap()]),
                    item: None,
                    label: self.label_of(from).await,
                    body: Body::parse("The body stays in yw.").unwrap(),
                    importance,
                    ack_required: true,
                },
            )
            .await
            .unwrap();
        (started.thread.record.id, started.message.record.id)
    }

    async fn label_of(&self, who: &Person) -> SessionLabel {
        let mut tx = self.deps.store.read().await.unwrap();
        tx.session(self.env.project, who.session)
            .await
            .unwrap()
            .unwrap()
            .label
    }

    /// A member of the project with a session of their own.
    pub(super) async fn person(&self, handle: &str) -> Person {
        let token = CreateMember::new(&self.deps)
            .execute(
                &self.env.alice.actor,
                CreateMemberInput {
                    member: new_member(handle),
                    role: Role::Member,
                },
            )
            .await
            .unwrap()
            .token;
        let actor: Actor = Authenticate::new(&self.deps)
            .execute(token.expose())
            .await
            .unwrap();
        let session = session(&self.deps, &actor, "box", &format!("box/{handle}")).await;
        Person { actor, session }
    }

    /// The member's pending notifications, oldest first.
    pub(super) async fn pending_of(&self, member: MemberId) -> Vec<NotificationRecord> {
        let mut tx = self.deps.store.read().await.unwrap();
        tx.pending_notifications(self.env.project)
            .await
            .unwrap()
            .into_iter()
            .filter(|n| n.member == member)
            .collect()
    }

    /// The member's one pending notification of this subject.
    pub(super) async fn pending(
        &self,
        member: MemberId,
        subject: NotifySubject,
    ) -> NotificationRecord {
        let found: Vec<NotificationRecord> = self
            .pending_of(member)
            .await
            .into_iter()
            .filter(|n| n.subject == subject)
            .collect();
        let [one] = found.as_slice() else {
            panic!("one pending notification of {subject}: {found:?}");
        };
        one.clone()
    }

    /// The notification of this id, in whatever state.
    pub(super) async fn notification(&self, id: NotificationId) -> Option<NotificationRecord> {
        let mut tx = self.deps.store.read().await.unwrap();
        tx.notification(self.env.project, id).await.unwrap()
    }

    /// The sends of a notification.
    pub(super) async fn sends_of(&self, notification: NotificationId) -> Vec<SendRecord> {
        let mut tx = self.deps.store.read().await.unwrap();
        tx.sends_of(self.env.project, notification).await.unwrap()
    }

    /// The member's channel of this kind.
    pub(super) async fn channel(
        &self,
        member: MemberId,
        kind: ChannelKind,
    ) -> Option<ChannelRecord> {
        let mut tx = self.deps.store.read().await.unwrap();
        tx.channels_of(self.env.project, member)
            .await
            .unwrap()
            .into_iter()
            .find(|channel| channel.kind == kind)
    }

    /// Whether no send of any project waits, now or later.
    pub(super) async fn queue_is_empty(&self) -> bool {
        let mut tx = self.deps.store.read().await.unwrap();
        tx.due_send_groups_any_project(self.now() + Duration::days(2), 100)
            .await
            .unwrap()
            .is_empty()
    }
}

/// The notices a channel took, oldest first.
pub(super) fn notices(sender: &RecordingSender) -> Vec<NoticeText> {
    sender
        .taken()
        .into_iter()
        .filter_map(|call| match call.what {
            Outgoing::Notice { text, .. } => Some(text),
            Outgoing::Plain(_) => None,
        })
        .collect()
}

/// The paths of every line of the notices a channel took, in order.
pub(super) fn paths(sender: &RecordingSender) -> Vec<String> {
    notices(sender)
        .into_iter()
        .flat_map(|notice| notice.lines.into_iter().map(|line| line.path))
        .collect()
}

/// The code a confirmation text carries.
pub(super) fn code_in(what: &Outgoing) -> String {
    let Outgoing::Plain(text) = what else {
        panic!("not a plain text: {what:?}");
    };
    let (_, after) = text.split_once(" is ").unwrap();
    after.chars().take(10).collect()
}

pub(super) fn failure(kind: SendFailureKind, reason: FailureReason) -> SendFailure {
    SendFailure { kind, reason }
}

pub(super) fn is_withdrawn(notification: &NotificationRecord) -> bool {
    matches!(notification.state, NotificationState::Withdrawn { .. })
}
