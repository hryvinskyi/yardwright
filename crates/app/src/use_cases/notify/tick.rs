//! The sweep that decides who is told about what, and records it for the sender.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use time::{Duration, OffsetDateTime};

use yw_domain::ids::{MemberId, MessageId, NotificationId, ProjectId, ThreadId};
use yw_domain::notify::{
    NOTIFY_AFTER, NOTIFY_LOOKBACK, NotifySubject, escalation_notification_due,
    message_notification_due,
};

use super::facts::{Scene, Shown, withdrawals};
use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::ports::{ChannelRegistry, Clock, IdGen, Store};
use crate::records::{ChannelState, NotificationRecord, NotificationState, SendRecord, SendState};
use crate::work::Work;

/// What one sweep did.
#[derive(Debug, Default)]
pub struct NotifySweep {
    /// How many projects were swept; the ones that failed are in `failed` instead.
    pub projects: usize,
    /// How many notifications were made.
    pub created: usize,
    /// How many notifications were withdrawn before they were sent.
    pub withdrawn: usize,
    /// The projects the sweep could not sweep, each with why; the others were swept all the same.
    pub failed: Vec<(ProjectId, AppError)>,
}

/// Decides, in every project served here where a member has a confirmed channel, who is told about
/// what, and records it for the sender: a notification for each raised message and each escalation
/// the domain's rules say is due to a member, and one send of it to each of their confirmed
/// channels of a kind the server sends on; and it withdraws each pending notification those rules
/// say is no longer to be sent, its waiting sends with it.
///
/// Each project is read in a transaction that only reads, then written in a short one of its own,
/// so the reading of many messages never holds the store's write lock. The write trusts what was
/// read: a notification is made once per member and subject however often it is recorded, and
/// the sender applies the withdraw rules again before it sends anything. The raised messages read
/// are those posted between [`NOTIFY_LOOKBACK`] ago, or the earliest confirmation of a channel in
/// the project when that is later, and [`NOTIFY_AFTER`] ago, both included. The service runs it on a schedule; it
/// acts for nobody and records no event, since a member's notifications are theirs alone.
pub struct TickNotifications {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    ids: Arc<dyn IdGen>,
    channels: Arc<ChannelRegistry>,
}

/// What the read of one project decided.
#[derive(Debug, Default)]
struct Decided {
    /// The notifications to make: member, subject and the subject's conversation.
    create: Vec<(MemberId, NotifySubject, ThreadId)>,
    /// The pending notifications to withdraw.
    withdraw: BTreeSet<NotificationId>,
}

impl TickNotifications {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            ids: deps.ids.clone(),
            channels: deps.channels.clone(),
        }
    }

    /// Sweeps every project served here with a confirmed channel once.
    ///
    /// # Errors
    /// [`AppError::Store`] when the projects cannot be listed; a project that fails is in the
    /// report instead.
    pub async fn execute(&self) -> Result<NotifySweep, AppError> {
        let mut tx = self.store.read().await?;
        let projects = tx.notify_projects().await?;
        drop(tx);
        let mut report = NotifySweep::default();
        for project in projects {
            match self.sweep(project).await {
                Ok((created, withdrawn)) => {
                    report.projects += 1;
                    report.created += created;
                    report.withdrawn += withdrawn;
                }
                Err(error) if error.takes_no_changes() => {}
                Err(error) => report.failed.push((project, error)),
            }
        }
        Ok(report)
    }

    /// Reads and decides, then records; answers how many notifications were made and withdrawn.
    async fn sweep(&self, project: ProjectId) -> Result<(usize, usize), AppError> {
        let now = self.clock.now();
        let decided = self.decide(project, now).await?;
        let mut work = Work::begin_unattended(&*self.store, project).await?;
        let mut created = 0;
        for (member, subject, thread) in decided.create {
            let notification = NotificationRecord {
                id: NotificationId(self.ids.next()),
                member,
                subject,
                thread,
                created_at: now,
                state: NotificationState::Pending,
            };
            if work.insert_notification(project, &notification).await? {
                created += 1;
            }
        }
        let mut withdrawn = 0;
        for id in decided.withdraw {
            let still_pending = work
                .notification(project, id)
                .await?
                .is_some_and(|n| n.state == NotificationState::Pending);
            if still_pending {
                work.set_notification_state(project, id, NotificationState::Withdrawn { at: now })
                    .await?;
                withdrawn += 1;
            }
        }
        give_sends(&mut work, &self.channels, now).await?;
        work.commit_quietly().await?;
        Ok((created, withdrawn))
    }

    /// Reads the project and decides what to make and what to withdraw.
    async fn decide(&self, project: ProjectId, now: OffsetDateTime) -> Result<Decided, AppError> {
        let mut work = Work::adopt(self.store.read().await?, project);
        let scene = Scene::load(&mut work).await?;
        let confirmed: BTreeMap<MemberId, OffsetDateTime> = scene.confirmed().collect();
        let pending = work.pending_notifications(project).await?;
        let mut decided = Decided {
            withdraw: withdrawals(&mut work, &scene, &pending, now).await?.0,
            ..Decided::default()
        };
        let Some(earliest) = confirmed.values().min().copied() else {
            return Ok(decided);
        };

        let from = earliest.max(now - NOTIFY_LOOKBACK);
        let to = now - NOTIFY_AFTER + Duration::nanoseconds(1);
        let raised = if from < to {
            work.raised_messages(project, from, to).await?
        } else {
            Vec::new()
        };
        let members: BTreeSet<MemberId> = confirmed.keys().copied().collect();
        let messages: BTreeSet<MessageId> = raised.iter().map(|r| r.message.id).collect();
        let shown = Shown::load(&mut work, &members, &messages).await?;
        let mut due = Vec::new();
        for message in &raised {
            let reached = scene.reached_by(message);
            for member in reached.intersection(&members) {
                let facts = scene.message_facts(message, &reached, *member, &shown);
                if message_notification_due(&facts, now) {
                    due.push((
                        *member,
                        NotifySubject::Message(message.message.id),
                        message.thread.id,
                    ));
                }
            }
        }
        for escalation in work.open_escalations(project).await? {
            for member in escalation.arbiters.intersection(&members) {
                let facts = scene.escalation_facts(
                    escalation.message,
                    &escalation.arbiters,
                    escalation.created_at,
                    *member,
                );
                if escalation_notification_due(&facts, now) {
                    due.push((
                        *member,
                        NotifySubject::Escalation(escalation.message),
                        escalation.thread,
                    ));
                }
            }
        }
        for (member, subject, thread) in due {
            if !work.has_notification(project, member, subject).await? {
                decided.create.push((member, subject, thread));
            }
        }
        Ok(decided)
    }
}

/// Gives each pending notification of the transaction's project one send to each confirmed
/// channel of its member, of a kind `channels` sends on, that it has none to yet, due at once.
async fn give_sends(
    work: &mut Work,
    channels: &ChannelRegistry,
    now: OffsetDateTime,
) -> Result<(), AppError> {
    let project = work.project_id();
    let pending = work.pending_notifications(project).await?;
    let mut kinds_of = BTreeMap::new();
    for notification in pending {
        let member = notification.member;
        if let Entry::Vacant(slot) = kinds_of.entry(member) {
            let confirmed: Vec<_> = work
                .channels_of(project, member)
                .await?
                .into_iter()
                .filter(|channel| matches!(channel.state, ChannelState::Confirmed { .. }))
                .map(|channel| channel.kind)
                .filter(|kind| channels.get(*kind).is_some())
                .collect();
            slot.insert(confirmed);
        }
        for kind in kinds_of.get(&member).into_iter().flatten() {
            let send = SendRecord {
                notification: notification.id,
                kind: *kind,
                state: SendState::Pending,
                attempts: 0,
                next_attempt_at: now,
            };
            work.insert_send(project, &send).await?;
        }
    }
    Ok(())
}
