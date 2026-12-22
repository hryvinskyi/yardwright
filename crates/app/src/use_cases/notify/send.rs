//! The sender: claims the sends that are due, one member's channel at a time, sends each group as
//! one notice, and records what the channel answered.

use std::collections::BTreeSet;
use std::sync::Arc;

use time::{Duration, OffsetDateTime};

use yw_domain::ids::{BatchId, NotificationId, ProjectId};
use yw_domain::notify::{
    Batch, ChannelAddress, NoticeText, SEND_LEASE, SendNext, after_failure, decide_batch, notice,
};

use super::facts::{Scene, subject_message, withdrawals};
use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::ports::{
    ChannelRegistry, ChannelSender, Clock, IdGen, Outgoing, SendFailure, Store, StoreError,
};
use crate::public_url::PublicUrl;
use crate::records::{
    ChannelRecord, ChannelState, NotificationState, SendGroup, SendRecord, SendState,
};
use crate::work::Work;

/// The most groups one pass claims. Each is sent within the adapter's time limit, so a pass ends
/// well before a claimed send's lease does.
pub const GROUPS_PER_PASS: usize = 10;

/// The window the hourly cap counts over.
const CAP_WINDOW: Duration = Duration::hours(1);

/// What one pass did. What became of a send is counted once it is stored.
#[derive(Debug, Default)]
pub struct SendReport {
    /// How many groups were claimed.
    pub groups: usize,
    /// How many notices the channels took.
    pub notices: usize,
    /// How many sends went out in them.
    pub sent: usize,
    /// How many sends failed and wait to be tried again.
    pub retried: usize,
    /// How many sends were given up.
    pub given_up: usize,
    /// How many notifications were withdrawn as they were claimed.
    pub withdrawn: usize,
    /// How many sends were dropped because they could not go out.
    pub dropped: usize,
    /// How many groups wait because their channel took as many notices as an hour allows.
    pub waiting: usize,
    /// How many channels broke because their address is gone.
    pub broken: usize,
    /// The groups whose project failed, each with why; the others were handled all the same.
    pub failed: Vec<(ProjectId, AppError)>,
}

/// Sends what is due, one pass: at most [`GROUPS_PER_PASS`] groups — a member's due sends on one
/// kind of channel in one project — oldest due first, each in turn.
///
/// A group is claimed in a transaction of its own. Inside it, each of its notifications that the
/// withdraw rules now say is no longer to be sent is withdrawn, so nothing seen or settled since
/// the last sweep goes out; each send that cannot go out is dropped — the member is gone, the
/// channel is missing or not confirmed, the server sends on no channel of its kind; a group whose
/// channel took as many notices as the last hour allows waits until the oldest of them is an hour
/// old; and the rest is held for [`SEND_LEASE`], so no other pass claims it, while its notice is
/// built from what the claim read. The notice is sent once, outside any transaction, to the
/// confirmed address the claim read, and the answer is recorded in a transaction of its own right
/// after: sent, with one batch for the notice; tried again after the next delay of the schedule;
/// given up; or, when the channel says the address is gone, the channel broken and every send
/// waiting for it dropped. A notification with no send left waiting, once its notice is recorded
/// or its sends that could not go out are dropped, is done, unless it was withdrawn meanwhile.
///
/// No group is claimed in a project that moved to another server. The answer to a notice claimed
/// before the project moved is recorded there all the same: notifications do not move with it, and
/// the notice would otherwise go out again should the project be reopened.
///
/// Nothing is retried here: the next pass is the retry. A notice whose answer could not be
/// recorded is sent again once its lease ends. Nothing is sent while the server has no public
/// address to link to. The service runs it on a schedule; it acts for nobody and records no event.
pub struct SendNotifications {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    ids: Arc<dyn IdGen>,
    channels: Arc<ChannelRegistry>,
    public_url: Option<PublicUrl>,
}

/// A group claimed for sending: where its notice goes, what it says, and the sends it carries.
struct Claimed {
    sender: Arc<dyn ChannelSender>,
    address: ChannelAddress,
    text: NoticeText,
    sends: Vec<SendRecord>,
}

/// What one transaction of a pass stores of a group's sends, as the report counts it.
#[derive(Default)]
struct Recorded {
    notices: usize,
    sent: usize,
    retried: usize,
    given_up: usize,
    broken: usize,
    withdrawn: usize,
    dropped: usize,
}

impl Recorded {
    /// Adds it to what the pass did.
    fn count_in(self, report: &mut SendReport) {
        report.notices += self.notices;
        report.sent += self.sent;
        report.retried += self.retried;
        report.given_up += self.given_up;
        report.broken += self.broken;
        report.withdrawn += self.withdrawn;
        report.dropped += self.dropped;
    }
}

/// What claiming a group came to.
enum Claim {
    /// Nothing to send now.
    Nothing,
    /// The channel took as many notices as the last hour allows.
    Waiting,
    /// A notice to send.
    Send(Claimed),
}

impl SendNotifications {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            ids: deps.ids.clone(),
            channels: deps.channels.clone(),
            public_url: deps.public_url.clone(),
        }
    }

    /// Runs one pass.
    ///
    /// # Errors
    /// [`AppError::Store`] when the due groups cannot be listed; a group that fails is in the
    /// report instead.
    pub async fn execute(&self) -> Result<SendReport, AppError> {
        let mut report = SendReport::default();
        let Some(base) = self.public_url.clone() else {
            return Ok(report);
        };
        if self.channels.is_empty() {
            return Ok(report);
        }
        let mut tx = self.store.read().await?;
        let groups = tx
            .due_send_groups_any_project(self.clock.now(), GROUPS_PER_PASS)
            .await?;
        drop(tx);
        for group in groups {
            report.groups += 1;
            match self.handle(group, &base, &mut report).await {
                Ok(()) => {}
                Err(error) if error.is_project_moved() => {}
                Err(error) => report.failed.push((group.project, error)),
            }
        }
        Ok(report)
    }

    /// Claims, sends and records one group.
    async fn handle(
        &self,
        group: SendGroup,
        base: &PublicUrl,
        report: &mut SendReport,
    ) -> Result<(), AppError> {
        let claimed = match self.claim(group, report).await? {
            Claim::Nothing => return Ok(()),
            Claim::Waiting => {
                report.waiting += 1;
                return Ok(());
            }
            Claim::Send(claimed) => claimed,
        };
        let outgoing = Outgoing::Notice {
            text: claimed.text.clone(),
            base: base.clone(),
        };
        let answer = claimed.sender.send(&claimed.address, &outgoing).await;
        self.record(group, &claimed, answer).await?.count_in(report);
        Ok(())
    }

    /// Claims the group's due sends in a transaction of its own.
    async fn claim(&self, group: SendGroup, report: &mut SendReport) -> Result<Claim, AppError> {
        let mut work = Work::begin_unattended(&*self.store, group.project).await?;
        let mut recorded = Recorded::default();
        let claim = self.claim_in(&mut work, group, &mut recorded).await?;
        work.commit_quietly().await?;
        recorded.count_in(report);
        Ok(claim)
    }

    /// What claiming the group's due sends comes to inside `work`: withdraws, drops, holds back
    /// for the cap, or leases them and builds their notice.
    async fn claim_in(
        &self,
        work: &mut Work,
        group: SendGroup,
        recorded: &mut Recorded,
    ) -> Result<Claim, AppError> {
        let now = self.clock.now();
        let project = group.project;
        let due = work
            .due_sends_of(project, group.member, group.kind, now)
            .await?;
        if due.is_empty() {
            return Ok(Claim::Nothing);
        }
        let scene = Scene::load(work).await?;
        let address = confirmed_address(work, group).await?;
        let sender = self.channels.get(group.kind).cloned();
        let (Some(sender), Some(address), true) = (sender, address, scene.is_present(group.member))
        else {
            for due in &due {
                work.delete_send(project, due.send.notification, group.kind)
                    .await?;
            }
            for due in &due {
                settle_if_over(work, due.send.notification, now).await?;
            }
            recorded.dropped += due.len();
            return Ok(Claim::Nothing);
        };

        let notifications: Vec<_> = due.iter().map(|d| d.notification.clone()).collect();
        let (mut withdrawn, raised) = withdrawals(work, &scene, &notifications, now).await?;
        let mut lines = Vec::new();
        let mut kept = Vec::new();
        for due in due {
            let notification = &due.notification;
            let line = raised
                .get(&subject_message(notification.subject))
                .and_then(|found| scene.notice_line(notification.subject, found));
            match line {
                Some(line) if !withdrawn.contains(&notification.id) => {
                    lines.push(line);
                    kept.push(due.send);
                }
                _ => {
                    withdrawn.insert(notification.id);
                }
            }
        }
        for id in &withdrawn {
            work.set_notification_state(project, *id, NotificationState::Withdrawn { at: now })
                .await?;
        }
        recorded.withdrawn += withdrawn.len();
        if kept.is_empty() {
            return Ok(Claim::Nothing);
        }

        let sent = work
            .sent_batches_since(project, group.member, group.kind, now - CAP_WINDOW)
            .await?;
        let hold_until = match decide_batch(&sent, now) {
            Batch::WaitUntil(at) => Some(at),
            Batch::SendNow => None,
        };
        for send in &mut kept {
            send.next_attempt_at = hold_until.unwrap_or(now + SEND_LEASE);
            work.update_send(project, send).await?;
        }
        if hold_until.is_some() {
            return Ok(Claim::Waiting);
        }
        let slug = work
            .project(project)
            .await?
            .ok_or_else(|| StoreError::Corrupt {
                what: "the project of a due send is not stored".to_owned(),
            })?
            .slug;
        Ok(Claim::Send(Claimed {
            sender,
            address,
            text: notice(&slug, lines),
            sends: kept,
        }))
    }

    /// Records what the channel answered for a claimed group.
    async fn record(
        &self,
        group: SendGroup,
        claimed: &Claimed,
        answer: Result<(), SendFailure>,
    ) -> Result<Recorded, AppError> {
        let now = self.clock.now();
        let project = group.project;
        let mut work = Work::begin_unattended(&*self.store, project).await?;
        let mut recorded = Recorded::default();
        match answer {
            Ok(()) => {
                let batch = BatchId(self.ids.next());
                for send in &claimed.sends {
                    let sent = SendRecord {
                        state: SendState::Sent { at: now, batch },
                        attempts: send.attempts.saturating_add(1),
                        ..send.clone()
                    };
                    if work.update_send(project, &sent).await? {
                        recorded.sent += 1;
                    }
                }
                recorded.notices += 1;
            }
            Err(failure) => {
                self.record_failure(&mut work, group, claimed, failure, now, &mut recorded)
                    .await?;
            }
        }
        let notifications: BTreeSet<NotificationId> =
            claimed.sends.iter().map(|send| send.notification).collect();
        for id in notifications {
            settle_if_over(&mut work, id, now).await?;
        }
        work.commit_despite_move().await?;
        Ok(recorded)
    }

    /// Records a failed notice: each send tried again or given up, and the channel broken when
    /// the address is gone.
    async fn record_failure(
        &self,
        work: &mut Work,
        group: SendGroup,
        claimed: &Claimed,
        failure: SendFailure,
        now: OffsetDateTime,
        recorded: &mut Recorded,
    ) -> Result<(), AppError> {
        let project = group.project;
        let mut gave_up = false;
        for send in &claimed.sends {
            let attempts = send.attempts.saturating_add(1);
            let (state, next_attempt_at) = match after_failure(attempts, failure.kind, now) {
                SendNext::RetryAt(at) => (SendState::Pending, at),
                SendNext::GiveUp => (
                    SendState::Failed {
                        at: now,
                        reason: failure.reason.as_str().to_owned(),
                    },
                    send.next_attempt_at,
                ),
            };
            let retried = state == SendState::Pending;
            let updated = SendRecord {
                state,
                attempts,
                next_attempt_at,
                ..send.clone()
            };
            if work.update_send(project, &updated).await? {
                if retried {
                    recorded.retried += 1;
                } else {
                    recorded.given_up += 1;
                    gave_up = true;
                }
            }
        }
        if failure.kind.breaks_channel() {
            break_channel(work, group, &claimed.address, failure, now).await?;
            recorded.broken += 1;
        }
        if failure.reason.concerns_operator() {
            tracing::error!(
                project = %project,
                channel = %group.kind,
                reason = %failure.reason,
                "the channel refused the server's credentials; check its configuration"
            );
        } else {
            tracing::warn!(
                project = %project,
                channel = %group.kind,
                reason = %failure.reason,
                gave_up,
                "a notice was not sent"
            );
        }
        Ok(())
    }
}

/// The member's confirmed address on the group's kind of channel; `None` when the channel is
/// missing or not confirmed.
async fn confirmed_address(
    work: &mut Work,
    group: SendGroup,
) -> Result<Option<ChannelAddress>, AppError> {
    let channel = work
        .channels_of(group.project, group.member)
        .await?
        .into_iter()
        .find(|channel| channel.kind == group.kind);
    Ok(channel.and_then(|channel| match channel.state {
        ChannelState::Confirmed { address, .. } => Some(address),
        ChannelState::Pending { .. } | ChannelState::Broken { .. } => None,
    }))
}

/// Breaks the member's channel, when it is still confirmed at the address the notice went to,
/// and drops every send waiting for it.
pub(in crate::use_cases) async fn break_channel(
    work: &mut Work,
    group: SendGroup,
    address: &ChannelAddress,
    failure: SendFailure,
    now: OffsetDateTime,
) -> Result<(), AppError> {
    let project = group.project;
    let channel = work
        .channels_of(project, group.member)
        .await?
        .into_iter()
        .find(|channel| channel.kind == group.kind);
    if let Some(channel) = channel
        && matches!(&channel.state, ChannelState::Confirmed { address: at, .. } if at == address)
    {
        let broken = ChannelRecord {
            state: ChannelState::Broken {
                address: address.clone(),
                at: now,
                reason: failure.reason.as_str().to_owned(),
            },
            ..channel
        };
        work.put_channel(project, &broken).await?;
    }
    work.delete_pending_sends_of(project, group.member, group.kind)
        .await?;
    Ok(())
}

/// Marks a pending notification done once none of its sends waits any more.
async fn settle_if_over(
    work: &mut Work,
    id: NotificationId,
    now: OffsetDateTime,
) -> Result<(), AppError> {
    let project = work.project_id();
    let pending = work
        .notification(project, id)
        .await?
        .is_some_and(|n| n.state == NotificationState::Pending);
    if !pending {
        return Ok(());
    }
    let waiting = work
        .sends_of(project, id)
        .await?
        .iter()
        .any(|send| send.state == SendState::Pending);
    if !waiting {
        work.set_notification_state(project, id, NotificationState::Done { at: now })
            .await?;
    }
    Ok(())
}
