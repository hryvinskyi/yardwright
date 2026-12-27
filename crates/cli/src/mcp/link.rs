//! The server's connection and registered session, and the operations the tools perform on them.
//! Each operation checks its input, makes the client's call of the same purpose, and answers the
//! client's typed answer or the [`Failure`] it stands for.

use std::collections::BTreeMap;
use std::path::PathBuf;

use yw_client::Client;
use yw_client::api::{
    Acked, ClaimRequest, Claimed, ConfirmAnswer, ConfirmChannel, CreatedItem, DropPrRequest,
    EditCheck, Ended, GrantAsked, Granted, Inbox, InboxRequest, MarkedRead, NarrowRequest,
    Narrowed, PostMessage, Posted, ReadTogether, ReadyList, ReviewRequest, Reviewed, Revoked,
    StartThread, Started, Status, TakeOverRequest, TakenOver, ThreadDetail,
};
use yw_client::api::{
    Dropped, Edited, EvidenceRequest, Finished, History, HoldRecorded, HoldRequest, HoldUntil,
    ItemDetail, ItemsPage, Lifted, LinkRequest, Linked, MoveRequest, Moved, NoteRequest, Noted,
    PageRequest, Published, ReasonRequest, SearchFound, SearchRequest, SimilarAnswerRequest,
    StageRequest, Staged, UnlinkRequest, Unlinked,
};
use yw_client::api::{
    Escalated, EscalationRequest, FeedbackGiven, HoldMode, NotifyChannels, ReleaseSlotRequest,
    SetChannel, SetChannelAnswer, SlotAnswer, SlotReleased, Slots, TakeSlotRequest, Took,
    WorktreeRelease, WorktreeReleased,
};
use yw_client::api::{TrackerAction, TrackerStatus, TrackerTokenCleared, TrackerTokenStatus};
use yw_client::locations::Locations;
use yw_client::state::WorktreeHoldRecord;
use yw_domain::escalation::EscalationSubject;
use yw_domain::ids::{HoldId, ItemId, SessionId};
use yw_domain::message::SessionLabel;
use yw_domain::report::MachineId;
use yw_domain::worktree::WorktreeName;

use crate::commands::check::Governed;
use crate::commands::feedback;
use crate::commands::notify::ChannelRemoved;
use crate::commands::work::branch::{self, NamedBranch};
use crate::commands::worktree::pool::Pool;
use crate::commands::worktree::project::ShellCommands;
use crate::commands::worktree::rescue::Author;
use crate::commands::worktree::take::{Ask, TakeError, Taken, TakenWorktree, Taker};
use crate::commands::worktree::{self, Listing, RandomIds};
use crate::context::{Connection, Context};
use crate::failure::Failure;
use crate::guard::SystemClock;
use crate::mcp::inputs::ItemKeyInput;
use crate::mcp::inputs::{
    AckInput, AskGrantInput, CheckInput, ClaimInput, EscalateInput, EscalationTarget,
    FeedbackInput, GrantInput, InboxInput, ItemsInput, KeyInput, NarrowInput, NewInput,
    NotifyInput, NotifyRequest, ReadInput, Reading, Releasing, ReviewInput, RevokeGrantInput,
    SearchInput, SendInput, Sending, SlotInput, SlotTakeInput, TakeoverInput, ThreadInput,
    WorktreeReleaseInput, WorktreeTakeInput,
};
use crate::mcp::inputs::{
    DoneInput, DropInput, EditInput, HistoryInput, HoldInput, LiftInput, LinkInput, MoveInput,
    NoteInput, PageInput, Place, StageInput, UnlinkInput, Wait,
};
use crate::mcp::inputs::{TrackerInput, TrackerRequest, TrackerTokenInput, TrackerTokenRequest};

/// The kind of agent the sessions of a tool server that pushes nothing report.
const AGENT: &str = "mcp";

/// How often a waiting slot take asks again.
const SLOT_POLL: std::time::Duration = std::time::Duration::from_secs(10);

/// How often a waiting worktree take asks again.
const WORKTREE_POLL: std::time::Duration = std::time::Duration::from_secs(5);

/// What `yw_notify` answered: the answer of the call its action made.
#[derive(Debug, serde::Serialize)]
#[serde(untagged)]
pub enum NotifyAnswer {
    /// Each kind of channel.
    Channels(NotifyChannels),
    /// A channel set, waiting for its code.
    Set(SetChannelAnswer),
    /// A channel confirmed.
    Confirmed(ConfirmAnswer),
    /// A channel removed.
    Removed(ChannelRemoved),
}

/// What `yw_tracker_token` answered: the answer of the call its action made.
#[derive(Debug, serde::Serialize)]
#[serde(untagged)]
pub enum TrackerTokenAnswer {
    /// Where the token stands.
    Status(TrackerTokenStatus),
    /// Whether there was a token to delete.
    Cleared(TrackerTokenCleared),
}

/// What `yw_tracker` answered: the answer of the call its action made.
#[derive(Debug, serde::Serialize)]
#[serde(untagged)]
pub enum TrackerAnswer {
    /// Where the writes stand.
    Status(TrackerStatus),
    /// The write retried or cancelled, as it stands now.
    Action(TrackerAction),
}

/// A worktree taken for an agent of the tool server's session: the worktree made ready, and what
/// the take did along the way.
#[derive(Debug, serde::Serialize)]
pub struct WorktreeTaken {
    /// The worktree, its path, its holder and what was done to it.
    #[serde(flatten)]
    pub taken: TakenWorktree,
    /// What the take said while it ran: work rescued onto a branch, a preparation that was
    /// started.
    pub notes: Vec<String>,
}

/// Either a new conversation or a message in one: what `yw_send` answers.
#[derive(Debug, serde::Serialize)]
#[serde(untagged)]
pub enum Sent {
    /// A conversation was started.
    Started(Started),
    /// A message was posted.
    Posted(Posted),
}

/// How the tool server's session is registered: under which name after the machine's, as which
/// kind of agent, and whether it can be woken while idle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Registration {
    /// The name after the machine's in its label.
    pub name: String,
    /// The kind of agent it reports.
    pub agent: &'static str,
    /// Whether it can be woken while idle.
    pub push: bool,
}

impl Registration {
    /// The session of a tool server that pushes nothing: `<host>/mcp-<pid>`, an `mcp` agent.
    pub fn own() -> Self {
        Self {
            name: format!("mcp-{}", std::process::id()),
            agent: AGENT,
            push: false,
        }
    }
}

/// A signed-in connection and the session the tool server registered on it.
pub struct Link {
    connection: Connection,
    session: SessionId,
    label: SessionLabel,
    cwd: PathBuf,
    locations: Locations,
    registration: Registration,
}

impl Link {
    /// Signs in and registers this process's session as `registration` says, and remembers it on
    /// this machine, so the hooks of a session registered under the same label find it.
    ///
    /// # Errors
    /// The [`Failure`] of signing in or of registering.
    pub async fn open(ctx: &Context, registration: Registration) -> Result<Self, Failure> {
        let connection = ctx.connect().await?;
        let locations = ctx.locations()?;
        let session = connection
            .register(registration.agent, &registration.name, registration.push)
            .await?;
        if let Err(error) = connection.state.remember_session(&session) {
            tracing::debug!(error = %error, "the session could not be remembered");
        }
        Ok(Self {
            connection,
            session: session.session_id,
            label: session.label,
            cwd: ctx.cwd.clone(),
            locations,
            registration,
        })
    }

    /// Registers the session again, which keeps its id and tells the server it still runs.
    ///
    /// # Errors
    /// The [`Failure`] of the call.
    pub async fn announce(&self) -> Result<(), Failure> {
        let registration = &self.registration;
        self.connection
            .register(registration.agent, &registration.name, registration.push)
            .await
            .map(|_| ())
    }

    /// The signed-in connection.
    pub fn connection(&self) -> &Connection {
        &self.connection
    }

    /// The session the tool server registered.
    pub fn session(&self) -> SessionId {
        self.session
    }

    /// Its label.
    pub fn label(&self) -> &SessionLabel {
        &self.label
    }

    /// How its session was registered.
    pub const fn registration(&self) -> &Registration {
        &self.registration
    }

    /// The live and stale claims and the areas held.
    ///
    /// # Errors
    /// The [`Failure`] of the call.
    pub async fn status(&self) -> Result<Status, Failure> {
        self.call(self.connection.client.status()).await
    }

    /// A page of the work the caller can pick up now, and why the other open items among it wait.
    ///
    /// # Errors
    /// The [`Failure`] of the call.
    pub async fn ready(&self, input: PageInput) -> Result<ReadyList, Failure> {
        self.call(self.connection.client.ready(&input.page())).await
    }

    /// A page of the work items that match the filter.
    ///
    /// # Errors
    /// A [`Failure`] for an invalid input, or of the call.
    pub async fn items(&self, input: ItemsInput) -> Result<ItemsPage, Failure> {
        let parent = self.named(input.parent.as_ref(), "parent").await?;
        let mut query = input.query(&self.connection.me.member.handle)?;
        query.parent = parent;
        self.call(self.connection.client.items_page(&query)).await
    }

    /// An item as an agent reads it: its fields, claim and context.
    ///
    /// # Errors
    /// A [`Failure`] for an invalid input, or of the call.
    pub async fn item(&self, input: KeyInput) -> Result<ItemDetail, Failure> {
        let item = self.resolve(&input.key.key("key")?).await?;
        self.call(self.connection.client.item(item)).await
    }

    /// Changes an item's fields, for a reason.
    ///
    /// # Errors
    /// A [`Failure`] for an invalid input, a refusal, or of the call.
    pub async fn edit(&self, input: EditInput) -> Result<Edited, Failure> {
        let mut request = input.request()?;
        let parent = input.parent()?;
        let item = self.resolve(&input.key.key("key")?).await?;
        request.parent = match parent {
            Some(Some(key)) => Some(Some(self.resolve(&key).await?)),
            Some(None) => Some(None),
            None => None,
        };
        self.call(self.connection.client.edit_item(item, &request))
            .await
    }

    /// Moves an item in the queue, for a reason.
    ///
    /// # Errors
    /// A [`Failure`] for an invalid input, a refusal, or of the call.
    pub async fn move_item(&self, input: MoveInput) -> Result<Moved, Failure> {
        let (place, reason) = input.place()?;
        let item = self.resolve(&input.key.key("key")?).await?;
        let mut request = MoveRequest {
            reason,
            ..MoveRequest::default()
        };
        match place {
            Place::Before(key) => request.before = Some(self.resolve(&key).await?),
            Place::After(key) => request.after = Some(self.resolve(&key).await?),
            Place::Top => request.top = true,
            Place::Bottom => request.bottom = true,
        }
        self.call(self.connection.client.move_item(item, &request))
            .await
    }

    /// Holds an item, or records the dependency waiting until another item is done means.
    ///
    /// # Errors
    /// A [`Failure`] for an invalid input, a refusal, or of the call.
    pub async fn hold(&self, input: HoldInput) -> Result<HoldRecorded, Failure> {
        let wait = input.wait()?;
        let item = self.resolve(&input.key.key("key")?).await?;
        let until = match wait {
            Wait::UntilItem(other, reaches) => HoldUntil::UntilItem {
                item: self.resolve(&other).await?,
                reaches,
            },
            Wait::UntilCommit(repo, commit, environment) => HoldUntil::UntilCommit {
                repo,
                commit,
                environment,
            },
            Wait::NeedsPerson => HoldUntil::NeedsPerson {},
        };
        let request = HoldRequest {
            until,
            text: input.text,
            key: None,
        };
        self.call(self.connection.client.hold(item, &request)).await
    }

    /// Lifts one of an item's holds, for a reason.
    ///
    /// # Errors
    /// A [`Failure`] for an invalid input, a refusal, or of the call.
    pub async fn lift(&self, input: LiftInput) -> Result<Lifted, Failure> {
        let reason = ReasonRequest {
            reason: input.reason()?,
        };
        let item = self.resolve(&input.key.key("key")?).await?;
        self.call(
            self.connection
                .client
                .lift(item, HoldId(input.hold), &reason),
        )
        .await
    }

    /// Adds a note to an item.
    ///
    /// # Errors
    /// A [`Failure`] for an invalid input, or of the call.
    pub async fn note(&self, input: NoteInput) -> Result<Noted, Failure> {
        let item = self.resolve(&input.key.key("key")?).await?;
        let request = NoteRequest {
            text: input.text,
            publish: input.publish.unwrap_or(false),
            files: Vec::new(),
            key: None,
        };
        self.call(self.connection.client.note(item, &request)).await
    }

    /// Moves a claimed item's work to another stage, for a reason.
    ///
    /// # Errors
    /// A [`Failure`] for an invalid input, a refusal, or of the call.
    pub async fn stage(&self, input: StageInput) -> Result<Staged, Failure> {
        let (stage, reason, only_from) = input.checked()?;
        let item = self.resolve(&input.key.key("key")?).await?;
        let request = StageRequest {
            stage,
            reason,
            only_from,
        };
        self.call(self.connection.client.set_stage(item, &request))
            .await
    }

    /// Drops an open item, for a reason.
    ///
    /// # Errors
    /// A [`Failure`] for an invalid input, a refusal, or of the call.
    pub async fn drop_item(&self, input: DropInput) -> Result<Dropped, Failure> {
        let reason = ReasonRequest {
            reason: input.reason()?,
        };
        let item = self.resolve(&input.key.key("key")?).await?;
        self.call(self.connection.client.drop_item(item, &reason))
            .await
    }

    /// Publishes an item in the project's tracker.
    ///
    /// # Errors
    /// A [`Failure`] for an invalid input, a refusal, or of the call.
    pub async fn publish(&self, input: KeyInput) -> Result<Published, Failure> {
        let item = self.resolve(&input.key.key("key")?).await?;
        self.call(self.connection.client.publish(item)).await
    }

    /// Links an item to another.
    ///
    /// # Errors
    /// A [`Failure`] for an invalid input, a refusal, or of the call.
    pub async fn link(&self, input: LinkInput) -> Result<Linked, Failure> {
        let kind = input.kind()?;
        let item = self.resolve(&input.key.key("key")?).await?;
        let other = self.resolve(&input.other.key("other")?).await?;
        self.call(
            self.connection
                .client
                .link(item, &LinkRequest { to: other, kind }),
        )
        .await
    }

    /// Takes back how an item relates to another, for a reason.
    ///
    /// # Errors
    /// A [`Failure`] for an invalid input, a refusal, or of the call.
    pub async fn unlink(&self, input: UnlinkInput) -> Result<Unlinked, Failure> {
        let (kind, reason) = input.taken_back()?;
        let item = self.resolve(&input.key.key("key")?).await?;
        let request = UnlinkRequest {
            to: self.resolve(&input.other.key("other")?).await?,
            kind,
            reason,
        };
        self.call(self.connection.client.unlink(item, &request))
            .await
    }

    /// A page of an item's history, newest first.
    ///
    /// # Errors
    /// A [`Failure`] for an invalid input, or of the call.
    pub async fn history(&self, input: HistoryInput) -> Result<History, Failure> {
        let item = self.resolve(&input.key.key("key")?).await?;
        let page = PageRequest {
            limit: input.limit,
            cursor: input.cursor,
        };
        self.call(self.connection.client.history(item, &page)).await
    }

    /// Creates an item, or finds the one its reference names. A local item waits for an answer
    /// about each open item like it: the failure lists those in `similar`, with the call that
    /// answers them.
    ///
    /// # Errors
    /// A [`Failure`] for an invalid input, one listing the similar open items still unanswered,
    /// or of the call.
    pub async fn new_item(&self, input: NewInput) -> Result<CreatedItem, Failure> {
        let mut item = input.item()?;
        item.parent = self.named(input.parent.as_ref(), "parent").await?;
        for (kind, key) in input.answers()? {
            item.answers.push(SimilarAnswerRequest {
                item: self.resolve(&key).await?,
                kind,
            });
        }
        self.call(self.connection.client.create_item(&item))
            .await
            .map_err(|mut failure| {
                if failure
                    .details
                    .as_deref()
                    .is_some_and(|details| !details.similar.is_empty())
                {
                    failure.message.push_str(
                        " Call yw_new again with the same fields and answers: one {item, kind} for each item in similar, kind one of same, follow_up, sibling, twin or differs.",
                    );
                }
                failure
            })
    }

    /// The items a phrase finds, best first.
    ///
    /// # Errors
    /// A [`Failure`] of the call.
    pub async fn search(&self, input: SearchInput) -> Result<SearchFound, Failure> {
        let request = SearchRequest {
            q: input.q,
            limit: input.limit,
        };
        self.call(self.connection.client.search(&request)).await
    }

    /// Claims an item, or renews the claim already held.
    ///
    /// # Errors
    /// A [`Failure`] for an invalid input, a refusal naming the holder, or of the call.
    pub async fn claim(&self, input: ClaimInput) -> Result<Claimed, Failure> {
        let key = input.key.key("key")?;
        let wide = input.wide()?;
        let named: Vec<NamedBranch> = input.branch()?.into_iter().collect();
        let branches = if named.is_empty() {
            BTreeMap::new()
        } else {
            let me = self.call(self.connection.client.me()).await?;
            branch::branches(&named, &self.connection, &me)?
        };
        let item = self.resolve(&key).await?;
        let request = ClaimRequest {
            session_id: self.session,
            kind: input.kind(),
            areas: input.areas,
            wide,
            branches,
        };
        self.call(self.connection.client.claim(item, &request))
            .await
    }

    /// Gives areas of the caller's claim up; an area another claim waited for moves to it.
    ///
    /// # Errors
    /// A [`Failure`] for an invalid input, a refusal, or of the call.
    pub async fn narrow(&self, input: NarrowInput) -> Result<Narrowed, Failure> {
        let item = self.resolve(&input.key.key("key")?).await?;
        let request = NarrowRequest { areas: input.areas };
        self.call(self.connection.client.narrow(item, &request))
            .await
    }

    /// Takes over a stale claim, telling the previous holder why.
    ///
    /// # Errors
    /// A [`Failure`] for an invalid input, a refusal when the claim is not stale, or of the call.
    pub async fn take_over(&self, input: TakeoverInput) -> Result<TakenOver, Failure> {
        let key = input.key.key("key")?;
        let reason = input.reason()?;
        let item = self.resolve(&key).await?;
        let request = TakeOverRequest {
            session_id: self.session,
            reason,
            kind: input.kind(),
            areas: input.areas,
        };
        self.call(self.connection.client.take_over(item, &request))
            .await
    }

    /// Releases the caller's claim.
    ///
    /// # Errors
    /// A [`Failure`] for an invalid input, or of the call.
    pub async fn release(&self, input: KeyInput) -> Result<Ended, Failure> {
        let item = self.resolve(&input.key.key("key")?).await?;
        self.call(self.connection.client.release(item)).await
    }

    /// Completes the caller's claim, with the evidence when given; an item done already takes
    /// the evidence instead.
    ///
    /// # Errors
    /// A [`Failure`] for an invalid input, or of the call.
    pub async fn done(&self, input: DoneInput) -> Result<Finished, Failure> {
        let item = self.resolve(&input.key.key("key")?).await?;
        match input.evidence {
            None => self
                .call(self.connection.client.done(item, None))
                .await
                .map(|ended| Finished::Completed(Box::new(ended))),
            Some(evidence) => {
                self.call(
                    self.connection
                        .client
                        .finish(item, &EvidenceRequest { evidence }),
                )
                .await
            }
        }
    }

    /// Records a pull request on the caller's claim, which waits in review from then on, or
    /// removes one recorded by mistake.
    ///
    /// # Errors
    /// A [`Failure`] for an invalid input, a refusal, or of the call.
    pub async fn review(&self, input: ReviewInput) -> Result<Reviewed, Failure> {
        let pr = input.pr()?;
        let head = input.head()?;
        let item = self.resolve(&input.key.key("key")?).await?;
        if input.drop {
            return self
                .call(self.connection.client.drop_pr(item, &DropPrRequest { pr }))
                .await;
        }
        let request = ReviewRequest {
            pr,
            more: input.more,
            head,
        };
        self.call(self.connection.client.review(item, &request))
            .await
    }

    /// The verdicts on paths about to change, judged by the settings the server holds now.
    /// Nothing is reserved.
    ///
    /// # Errors
    /// A [`Failure`] for an invalid input or a directory that is no checkout, or of the call.
    pub async fn check(&self, input: CheckInput) -> Result<EditCheck, Failure> {
        let given = input.paths()?;
        let me = self.call(self.connection.client.me()).await?;
        let governed = Governed::of(&self.connection, &me)?;
        let paths = given
            .iter()
            .map(|path| governed.relative(&self.cwd, path))
            .collect::<Result<Vec<_>, _>>()?;
        let verdicts = governed
            .verdicts(&self.connection, self.session, paths)
            .await?;
        Ok(EditCheck { verdicts })
    }

    /// Lets another member edit inside an area the caller holds.
    ///
    /// # Errors
    /// A [`Failure`] for an invalid input, or of the call.
    pub async fn grant(&self, input: GrantInput) -> Result<Granted, Failure> {
        let item = self.resolve(&input.key.key("key")?).await?;
        let request = input.request(item)?;
        self.call(self.connection.client.grant(&request)).await
    }

    /// Revokes a grant, as its grantor or an admin; the server decides which may.
    ///
    /// # Errors
    /// A [`Failure`] for an invalid input, or of the call.
    pub async fn revoke_grant(&self, input: RevokeGrantInput) -> Result<Revoked, Failure> {
        let grant = input.id()?;
        self.call(self.connection.client.revoke_grant(grant)).await
    }

    /// Asks whoever holds an area for a grant there, for the caller's claim on an item.
    ///
    /// # Errors
    /// A [`Failure`] for an invalid input, or of the call.
    pub async fn ask_grant(&self, input: AskGrantInput) -> Result<GrantAsked, Failure> {
        let item = self.resolve(&input.key.key("key")?).await?;
        self.call(self.connection.client.ask_grant(&input.request(item)))
            .await
    }

    /// Starts a conversation or posts to one.
    ///
    /// # Errors
    /// A [`Failure`] for an invalid input, or of the call.
    pub async fn send(&self, input: SendInput) -> Result<Sent, Failure> {
        match input.sending()? {
            Sending::Reply {
                thread,
                body,
                importance,
                ack_required,
            } => {
                let message = PostMessage {
                    label: self.label.clone(),
                    body,
                    importance,
                    ack_required,
                };
                let posted = self
                    .call(self.connection.client.post_message(thread, &message))
                    .await?;
                Ok(Sent::Posted(posted))
            }
            Sending::Start {
                to,
                subject,
                item,
                body,
                importance,
                ack_required,
            } => {
                let item = match item {
                    Some(key) => Some(self.resolve(&key).await?),
                    None => None,
                };
                let start = StartThread {
                    subject,
                    to,
                    item,
                    label: self.label.clone(),
                    body,
                    importance,
                    ack_required,
                };
                let started = self
                    .call(self.connection.client.start_thread(&start))
                    .await?;
                Ok(Sent::Started(started))
            }
        }
    }

    /// The conversations waiting for the caller, and when asked the messages awaiting their
    /// acknowledgement.
    ///
    /// # Errors
    /// The [`Failure`] of the call.
    pub async fn inbox(&self, input: InboxInput) -> Result<Inbox, Failure> {
        let asked = InboxRequest {
            unread: input.unread.unwrap_or(false),
            unacked: input.unacked.unwrap_or(false),
            deliverable: false,
        };
        self.call(self.connection.client.inbox(asked)).await
    }

    /// Acknowledges a message the caller was sent.
    ///
    /// # Errors
    /// A [`Failure`] for an invalid input, or of the call.
    pub async fn ack(&self, input: AckInput) -> Result<Acked, Failure> {
        let message = input.id()?;
        self.call(self.connection.client.ack(message)).await
    }

    /// Asks the project's arbiters to settle a dispute about a work item, a slot or a
    /// conversation.
    ///
    /// # Errors
    /// A [`Failure`] for an invalid input, a refusal when the project names no other arbiter, or
    /// of the call.
    pub async fn escalate(&self, input: EscalateInput) -> Result<Escalated, Failure> {
        let reason = input.reason()?;
        let subject = match input.target()? {
            EscalationTarget::Item(key) => EscalationSubject::Item(self.resolve(&key).await?),
            EscalationTarget::Slot(slot) => EscalationSubject::Slot(slot),
            EscalationTarget::Thread(thread) => EscalationSubject::Thread(thread),
        };
        self.call(
            self.connection
                .client
                .escalate(&EscalationRequest::about(subject, reason)),
        )
        .await
    }

    /// Lists, sets, confirms or removes one of the caller's outside channels.
    ///
    /// # Errors
    /// A [`Failure`] for an invalid input, or of the call.
    pub async fn notify(&self, input: NotifyInput) -> Result<NotifyAnswer, Failure> {
        let client = &self.connection.client;
        match input.request()? {
            NotifyRequest::List => self
                .call(client.notify_channels())
                .await
                .map(NotifyAnswer::Channels),
            NotifyRequest::Set { kind, address } => self
                .call(client.set_channel(kind, &SetChannel { address }))
                .await
                .map(NotifyAnswer::Set),
            NotifyRequest::Confirm { code } => self
                .call(client.confirm_channel(&ConfirmChannel { code }))
                .await
                .map(NotifyAnswer::Confirmed),
            NotifyRequest::Remove { kind } => {
                self.call(client.remove_channel(kind)).await?;
                Ok(NotifyAnswer::Removed(ChannelRemoved {
                    kind,
                    state: "none",
                }))
            }
        }
    }

    /// Where the caller's GitHub token stands, or deletes it.
    ///
    /// # Errors
    /// A [`Failure`] for an invalid input, or of the call.
    pub async fn tracker_token(
        &self,
        input: TrackerTokenInput,
    ) -> Result<TrackerTokenAnswer, Failure> {
        let client = &self.connection.client;
        match input.request()? {
            TrackerTokenRequest::Status => self
                .call(client.tracker_token())
                .await
                .map(|answer| TrackerTokenAnswer::Status(answer.token)),
            TrackerTokenRequest::Clear => self
                .call(client.clear_tracker_token())
                .await
                .map(TrackerTokenAnswer::Cleared),
        }
    }

    /// Where the project's writes to GitHub stand, or the retry or cancel of one.
    ///
    /// # Errors
    /// A [`Failure`] for an invalid input, or of the call.
    pub async fn tracker(&self, input: TrackerInput) -> Result<TrackerAnswer, Failure> {
        let client = &self.connection.client;
        match input.request()? {
            TrackerRequest::Status => self
                .call(client.tracker_status())
                .await
                .map(|answer| TrackerAnswer::Status(answer.tracker)),
            TrackerRequest::Retry(id) => self
                .call(client.retry_tracker_action(id))
                .await
                .map(|answer| TrackerAnswer::Action(answer.action)),
            TrackerRequest::Cancel(id) => self
                .call(client.cancel_tracker_action(id))
                .await
                .map(|answer| TrackerAnswer::Action(answer.action)),
        }
    }

    /// Tells the project's admins that a refusal was wrong, or that a rebase conflict was resolved
    /// by hand.
    ///
    /// # Errors
    /// A [`Failure`] for an invalid input, a file outside the checkout, or of the call.
    pub async fn feedback(&self, input: FeedbackInput) -> Result<FeedbackGiven, Failure> {
        let on = input.on()?;
        let reason = input.reason()?;
        feedback::give(&self.connection, &self.cwd, on, reason).await
    }

    /// A conversation and its messages. Showing it does not mark it read.
    ///
    /// # Errors
    /// A [`Failure`] for an invalid input, or of the call.
    pub async fn thread(&self, input: ThreadInput) -> Result<ThreadDetail, Failure> {
        let thread = input.id()?;
        self.call(self.connection.client.thread(thread)).await
    }

    /// Marks a conversation read, or together every message yw wrote or every message about a
    /// work item.
    ///
    /// # Errors
    /// A [`Failure`] for an invalid input, or of the call.
    pub async fn mark_read(&self, input: ReadInput) -> Result<MarkedRead, Failure> {
        let together = match input.reading()? {
            Reading::Thread(thread) => {
                return self.call(self.connection.client.mark_read(thread)).await;
            }
            Reading::FromDibs => ReadTogether::FromDibs,
            Reading::Item(key) => ReadTogether::Item(self.resolve(&key).await?),
        };
        self.call(self.connection.client.mark_read_together(together))
            .await
    }

    /// Takes a slot, renews the caller's hold, or queues them; with a wait, asks again every 10
    /// seconds until it is theirs or the wait is over.
    ///
    /// # Errors
    /// A [`Failure`] for an invalid input, or of the call.
    pub async fn slot_take(&self, input: SlotTakeInput) -> Result<Took, Failure> {
        let slot = input.slot()?;
        let item = match &input.item {
            Some(key) => Some(self.resolve(&key.key("item")?).await?),
            None => None,
        };
        let request = TakeSlotRequest {
            session_id: self.session,
            purpose: input.purpose()?,
            item,
            mode: HoldMode::Session,
            workflow: None,
            sha: None,
        };
        self.call(crate::commands::slot::take_waiting(
            &self.connection.client,
            &slot,
            &request,
            input.wait()?,
            SLOT_POLL,
        ))
        .await
    }

    /// Releases a slot the caller holds.
    ///
    /// # Errors
    /// A [`Failure`] for an invalid input, or of the call.
    pub async fn slot_release(&self, input: SlotInput) -> Result<SlotReleased, Failure> {
        let slot = input.slot()?;
        self.call(
            self.connection
                .client
                .release_slot(&slot, &ReleaseSlotRequest::default()),
        )
        .await
    }

    /// Leaves a slot's queue, or gives up the offer to the caller.
    ///
    /// # Errors
    /// A [`Failure`] for an invalid input, or of the call.
    pub async fn slot_leave(&self, input: SlotInput) -> Result<SlotAnswer, Failure> {
        let slot = input.slot()?;
        self.call(self.connection.client.leave_slot(&slot)).await
    }

    /// Every slot and where it stands.
    ///
    /// # Errors
    /// The [`Failure`] of the call.
    pub async fn slots(&self) -> Result<Slots, Failure> {
        self.call(self.connection.client.slots()).await
    }

    /// Takes a worktree of the checkout's pool for a fresh agent of this session, rescues the
    /// work it held, resets it (or prepares it), and answers it with the agent key; with a wait,
    /// asks again every 5 seconds until one is released or the wait is over. The take runs on a
    /// thread of its own, as the project's commands it waits for may run for minutes.
    ///
    /// # Errors
    /// A [`Failure`] for an invalid input, a directory whose checkout lends no worktrees, every
    /// worktree held past the wait, a worktree that would not become ready, or of the call.
    pub async fn worktree_take(&self, input: WorktreeTakeInput) -> Result<WorktreeTaken, Failure> {
        let purpose = input.purpose()?;
        let wait = input.wait()?;
        let item = match &input.item {
            Some(key) => Some(self.resolve(&key.key("item")?).await?),
            None => None,
        };
        let pool = self.pool()?;
        let machine = worktree::machine(&self.locations)?;
        let ask = Ask {
            session: self.session,
            agent: Some(worktree::minted(&RandomIds)?),
            purpose,
            item,
            wait,
            deadline: None,
            poll_every: WORKTREE_POLL,
        };
        let client = self.connection.client.clone();
        let author = Author::of(&self.connection.me.member);
        let (taken, notes) = tokio::task::spawn_blocking(move || {
            take_on_a_thread(&client, &pool, machine, author, &ask)
        })
        .await
        .map_err(|_| Failure::config("worktree_take", "The worktree take did not finish."))??;
        let taken = worktree::took(&self.connection, taken)?;
        Ok(WorktreeTaken { taken, notes })
    }

    /// Releases a worktree the caller holds, by its name or by the agent key its take answered. By
    /// name, only a worktree this machine records as taken for this session or one of its agents
    /// is let go of: whoever else holds it may be working in it, and the next take would rescue
    /// and reset the tree under them.
    ///
    /// # Errors
    /// A [`Failure`] for an invalid input, a worktree the pool does not have, one this session did
    /// not take, or of the call.
    pub async fn worktree_release(
        &self,
        input: WorktreeReleaseInput,
    ) -> Result<WorktreeReleased, Failure> {
        let releasing = input.releasing()?;
        let pool = self.pool()?;
        let release = match releasing {
            Releasing::Worktree(name) => {
                let worktree = pool.known(&name)?;
                let record = pool.files().hold(&worktree);
                if let Some(refused) = not_this_sessions(&worktree, record.as_ref(), self.session) {
                    return Err(Failure::refused("worktree_not_yours", refused));
                }
                WorktreeRelease::Worktree { worktree }
            }
            Releasing::Agent(agent) => WorktreeRelease::Holder {
                holder_session: self.session,
                agent: Some(agent),
            },
        };
        let machine = worktree::machine(&self.locations)?;
        worktree::release_hold(&self.connection, &pool, machine, self.session, release).await
    }

    /// Every worktree of the checkout's pool and where it stands: prepared or not, who holds it
    /// and why, whether it is set aside as broken, and the branches its work was rescued on.
    ///
    /// # Errors
    /// A [`Failure`] for a directory whose checkout lends no worktrees, or of the call.
    pub async fn worktrees(&self) -> Result<Listing, Failure> {
        let pool = self.pool()?;
        let machine = worktree::machine(&self.locations)?;
        let holds = match worktree::own_holds(&self.connection, &pool, &machine).await {
            Ok(holds) => Some(holds),
            Err(error) if error.is_unavailable() => None,
            Err(error) => return Err(self.connection.failed(error)),
        };
        Ok(worktree::listing(&pool, holds))
    }

    /// The pool of the checkout the tool server runs in, or of the checkout whose worktree that
    /// is.
    fn pool(&self) -> Result<Pool, Failure> {
        let here = self.connection.checkout.as_ref().ok_or_else(|| {
            Failure::config(
                "no_checkout",
                "No .yw.toml governs this directory (nor the older .dibs.toml); start the tool server in a checkout whose repository declares a pool of worktrees in .git/yw/worktrees.toml, or in one of its worktrees.",
            )
        })?;
        Pool::locate(here, self.locations.state_dir()).map(|(pool, _)| pool)
    }

    /// The item `field` names, when the input gives one.
    async fn named(
        &self,
        given: Option<&ItemKeyInput>,
        field: &str,
    ) -> Result<Option<ItemId>, Failure> {
        match given {
            Some(key) => Ok(Some(self.resolve(&key.key(field)?).await?)),
            None => Ok(None),
        }
    }

    async fn resolve(&self, key: &yw_domain::item::ItemKey) -> Result<ItemId, Failure> {
        self.connection.resolve(key).await
    }

    async fn call<T>(
        &self,
        call: impl Future<Output = Result<T, yw_client::ClientError>>,
    ) -> Result<T, Failure> {
        call.await.map_err(|error| self.connection.failed(error))
    }
}

/// Why the tools of `session` may not release `worktree`, which this machine records as taken for
/// `record`; `None` when the record names that session or one of its agents.
fn not_this_sessions(
    worktree: &WorktreeName,
    record: Option<&WorktreeHoldRecord>,
    session: SessionId,
) -> Option<String> {
    let held = match record {
        Some(record) if record.session_id == session => return None,
        Some(record) if record.agent.is_some() => {
            format!("{worktree} is held by an agent of another session")
        }
        Some(_) => format!("{worktree} is held by another session"),
        None => format!("This machine records no take of {worktree}"),
    };
    Some(format!(
        "{held}, and these tools release only the worktrees this session took; a person releases any with yw worktree release {worktree}."
    ))
}

/// Runs a take to its end on the calling thread, which may block for as long as the project's
/// commands run, with the notes it made.
fn take_on_a_thread(
    client: &Client,
    pool: &Pool,
    machine: MachineId,
    author: Author,
    ask: &Ask,
) -> Result<(Result<Taken, TakeError>, Vec<String>), Failure> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| Failure::config("no_runtime", "The worktree take could not start."))?;
    let notes = std::cell::RefCell::new(Vec::new());
    let note = |text: &str| notes.borrow_mut().push(text.to_owned());
    let taker = Taker {
        client,
        machine,
        pool,
        commands: &ShellCommands,
        clock: &SystemClock,
        author,
        notes: &note,
    };
    let taken = runtime.block_on(taker.take(ask));
    Ok((taken, notes.into_inner()))
}

#[cfg(test)]
mod tests {
    use time::OffsetDateTime;

    use yw_domain::worktree::AgentKey;

    use super::*;

    fn record(session: u64, agent: Option<&str>) -> WorktreeHoldRecord {
        WorktreeHoldRecord {
            session_id: SessionId(session),
            agent: agent.map(|agent| AgentKey::parse(agent).unwrap()),
            purpose: None,
            item: None,
            item_learned: false,
            managed_run: false,
            taken_at: OffsetDateTime::UNIX_EPOCH,
            reset_done: true,
        }
    }

    #[test]
    fn the_tools_release_by_name_only_what_their_session_took() {
        let name = WorktreeName::parse("worktree2").unwrap();
        let mine = SessionId(4);
        assert_eq!(
            not_this_sessions(&name, Some(&record(4, Some("cli-1"))), mine),
            None
        );
        assert_eq!(not_this_sessions(&name, Some(&record(4, None)), mine), None);
        assert_eq!(
            not_this_sessions(&name, Some(&record(5, Some("a1"))), mine).unwrap(),
            "worktree2 is held by an agent of another session, and these tools release only the worktrees this session took; a person releases any with yw worktree release worktree2."
        );
        assert!(
            not_this_sessions(&name, Some(&record(5, None)), mine)
                .unwrap()
                .starts_with("worktree2 is held by another session,")
        );
        assert!(
            not_this_sessions(&name, None, mine)
                .unwrap()
                .starts_with("This machine records no take of worktree2,")
        );
    }
}
