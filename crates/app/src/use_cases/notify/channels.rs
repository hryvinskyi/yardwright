//! A member's own outside channels: listing them, setting one and confirming it with its code,
//! and removing one.

use std::sync::Arc;

use async_trait::async_trait;
use time::{Duration, OffsetDateTime};

use yw_domain::notify::{
    CONFIRM_FOR, ChannelAddress, ChannelKind, ConfirmCode, ConfirmRefused, PendingConfirm,
    confirm_text, decide_confirm,
};
use yw_domain::project::ProjectSlug;

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::ports::{
    ChannelRegistry, ChannelSender, Clock, LinkInbox, Outgoing, Store, TokenGenerator, TokenHasher,
};
use crate::records::{ChannelRecord, ChannelState};
use crate::token::{TokenHash, confirm_code};
use crate::work::Work;

/// How long after a code was drawn for a kind of channel the next one may be asked for, whatever
/// became of the channel in between, so that a member cannot have yw send codes to an address
/// without end.
pub const CODE_RESEND_AFTER: Duration = Duration::minutes(1);

/// One kind of channel as a member sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelView {
    /// The kind.
    pub kind: ChannelKind,
    /// Whether the server can tell anyone through it now.
    pub offered: bool,
    /// The member's channel of the kind; `None` when they have none.
    pub standing: Option<ChannelStanding>,
}

/// Where a member's channel stands, without its code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChannelStanding {
    /// Waiting for its code.
    Pending {
        /// Where the code went; `None` for a chat still to be linked.
        address: Option<ChannelAddress>,
        /// When the code stops being valid.
        expires_at: OffsetDateTime,
    },
    /// yw tells the member through it.
    Confirmed {
        /// The address.
        address: ChannelAddress,
        /// When it was confirmed.
        at: OffsetDateTime,
        /// Whether a link sent there signs a browser in as them.
        signs_in: bool,
    },
    /// The channel said the address is gone; nothing goes there until it is set again.
    Broken {
        /// The address that was confirmed.
        address: ChannelAddress,
        /// When it broke.
        at: OffsetDateTime,
        /// Why, as a short category.
        reason: String,
    },
}

/// What setting a channel came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChannelSet {
    /// A code went to the address; the member enters it to confirm the channel.
    CodeSent {
        /// The kind.
        kind: ChannelKind,
        /// When the code stops being valid.
        expires_at: OffsetDateTime,
    },
    /// The member sends this code to the bot, from the chat that is to become the channel.
    LinkCode {
        /// The code, shown to the member once.
        code: ConfirmCode,
        /// The bot to send it to.
        bot_name: String,
        /// When the code stops being valid.
        expires_at: OffsetDateTime,
    },
}

/// A channel a code confirmed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfirmedChannel {
    /// Its kind.
    pub kind: ChannelKind,
    /// Its address.
    pub address: ChannelAddress,
}

/// A member's channels, for people only. Each is the member's own setting, so nothing here records
/// an event.
///
/// Setting a channel replaces the member's channel of that kind, a confirmed one included, with
/// one waiting for a new code, and drops every send that waited for that kind: nothing but the code
/// goes to an address that is not confirmed. A kind the server sends on is confirmed in one of two
/// ways: a code sent to the address the member gives, which they enter here; or a code they send
/// the server's bot from the chat that becomes the channel. A code goes out only after the pending
/// channel is committed, and a code that did not go out leaves no pending channel behind. A new
/// code for a kind waits [`CODE_RESEND_AFTER`] after the last one that went out, even when that
/// channel was removed, confirmed, ended by wrong codes or broken since; a code that did not go
/// out does not count.
///
/// A code is entered within [`CONFIRM_FOR`], for one kind of channel or for whichever waits for it.
/// One that matches a pending channel it is entered for decides that channel alone. One that matches
/// none counts a wrong try on each of them still valid, ends each one left with no try, and answers
/// the fewest tries left.
pub struct ManageChannels {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    tokens: Arc<dyn TokenGenerator>,
    hasher: Arc<dyn TokenHasher>,
    channels: Arc<ChannelRegistry>,
    link_inbox: Option<Arc<dyn LinkInbox>>,
}

/// What a strategy of confirmation has to hand out a code.
struct HandOut<'a> {
    kind: ChannelKind,
    sender: &'a Arc<dyn ChannelSender>,
    link_inbox: Option<&'a Arc<dyn LinkInbox>>,
    address: Option<&'a ChannelAddress>,
    project: &'a ProjectSlug,
    code: ConfirmCode,
    expires_at: OffsetDateTime,
}

/// How a kind of channel is confirmed.
#[async_trait]
trait Confirmation: Send + Sync {
    /// Whether the server can confirm a channel of `kind` with what it has.
    fn offered(
        &self,
        kind: ChannelKind,
        channels: &ChannelRegistry,
        link_inbox: Option<&Arc<dyn LinkInbox>>,
    ) -> bool;

    /// The address a channel of `kind` is set to from what the member gave; `None` when the
    /// address is learned later.
    ///
    /// # Errors
    /// [`AppError::ChannelAddressInvalid`] for a text that is no address of the kind.
    fn address(
        &self,
        kind: ChannelKind,
        given: Option<&str>,
    ) -> Result<Option<ChannelAddress>, AppError>;

    /// Hands the code out, once the pending channel is committed.
    ///
    /// # Errors
    /// [`AppError::ChannelUnreachable`] when the channel did not take it;
    /// [`AppError::ChannelUnavailable`] when what it needs is gone.
    async fn hand_out(&self, out: HandOut<'_>) -> Result<ChannelSet, AppError>;
}

/// A code sent to the address the member gave, which they enter to confirm it.
struct CodeToAddress;

#[async_trait]
impl Confirmation for CodeToAddress {
    fn offered(
        &self,
        kind: ChannelKind,
        channels: &ChannelRegistry,
        _link_inbox: Option<&Arc<dyn LinkInbox>>,
    ) -> bool {
        channels.get(kind).is_some()
    }

    fn address(
        &self,
        kind: ChannelKind,
        given: Option<&str>,
    ) -> Result<Option<ChannelAddress>, AppError> {
        Ok(Some(ChannelAddress::parse(
            kind,
            given.unwrap_or_default(),
        )?))
    }

    async fn hand_out(&self, out: HandOut<'_>) -> Result<ChannelSet, AppError> {
        let to = out.address.ok_or(AppError::ChannelUnavailable)?;
        let text = Outgoing::Plain(confirm_text(out.project, &out.code));
        match out.sender.send(to, &text).await {
            Ok(()) => Ok(ChannelSet::CodeSent {
                kind: out.kind,
                expires_at: out.expires_at,
            }),
            Err(failure) => {
                tracing::warn!(
                    channel = %out.kind,
                    reason = %failure.reason,
                    "a confirmation code was not sent"
                );
                Err(AppError::ChannelUnreachable)
            }
        }
    }
}

/// A code the member sends the server's bot from the chat that becomes the channel.
struct LinkFromChat;

#[async_trait]
impl Confirmation for LinkFromChat {
    fn offered(
        &self,
        kind: ChannelKind,
        channels: &ChannelRegistry,
        link_inbox: Option<&Arc<dyn LinkInbox>>,
    ) -> bool {
        channels.get(kind).is_some() && link_inbox.is_some()
    }

    fn address(
        &self,
        _kind: ChannelKind,
        _given: Option<&str>,
    ) -> Result<Option<ChannelAddress>, AppError> {
        Ok(None)
    }

    async fn hand_out(&self, out: HandOut<'_>) -> Result<ChannelSet, AppError> {
        let inbox = out.link_inbox.ok_or(AppError::ChannelUnavailable)?;
        Ok(ChannelSet::LinkCode {
            code: out.code,
            bot_name: inbox.bot_name().to_owned(),
            expires_at: out.expires_at,
        })
    }
}

/// How each kind of channel is confirmed.
static CONFIRMATIONS: [(ChannelKind, &dyn Confirmation); 3] = [
    (ChannelKind::Slack, &CodeToAddress),
    (ChannelKind::Telegram, &LinkFromChat),
    (ChannelKind::Email, &CodeToAddress),
];

/// How a channel of `kind` is confirmed; `None` for a kind no strategy confirms.
fn confirmation(kind: ChannelKind) -> Option<&'static dyn Confirmation> {
    CONFIRMATIONS
        .iter()
        .find(|(of, _)| *of == kind)
        .map(|(_, strategy)| *strategy)
}

/// A pending channel that waits for a code at an address.
struct Waiting {
    record: ChannelRecord,
    address: ChannelAddress,
    code: TokenHash,
    pending: PendingConfirm,
}

impl Waiting {
    fn of(record: ChannelRecord) -> Option<Self> {
        let ChannelState::Pending {
            address: Some(address),
            code,
            expires_at,
            tries_used,
        } = &record.state
        else {
            return None;
        };
        Some(Self {
            address: address.clone(),
            code: code.clone(),
            pending: PendingConfirm {
                expires_at: *expires_at,
                tries_used: *tries_used,
            },
            record,
        })
    }
}

impl ManageChannels {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            tokens: deps.tokens.clone(),
            hasher: deps.hasher.clone(),
            channels: deps.channels.clone(),
            link_inbox: deps.link_inbox.clone(),
        }
    }

    /// Whether the server can confirm a channel of `kind` now.
    fn offered(&self, kind: ChannelKind) -> bool {
        confirmation(kind).is_some_and(|strategy| {
            strategy.offered(kind, &self.channels, self.link_inbox.as_ref())
        })
    }

    /// Every kind the server offers, and every kind the caller has a channel of, ordered by kind.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::Store`] when the store fails.
    pub async fn list(&self, actor: &Actor) -> Result<Vec<ChannelView>, AppError> {
        actor.require_person()?;
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        let mine = work.channels_of(actor.project, actor.member).await?;
        drop(work);
        Ok(ChannelKind::ALL
            .into_iter()
            .filter_map(|kind| {
                let standing = mine
                    .iter()
                    .find(|channel| channel.kind == kind)
                    .map(|channel| standing(&channel.state));
                let offered = self.offered(kind);
                (offered || standing.is_some()).then_some(ChannelView {
                    kind,
                    offered,
                    standing,
                })
            })
            .collect())
    }

    /// Sets the caller's channel of `kind` to the address they give, or, for a chat to be linked,
    /// to none, and hands out its code.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::ChannelUnavailable`] when the
    /// server cannot confirm a channel of the kind; [`AppError::ChannelAddressInvalid`] for an
    /// address that is none of the kind; [`AppError::CodeTooSoon`] within [`CODE_RESEND_AFTER`]
    /// of the last code of the kind; [`AppError::ChannelUnreachable`] when the code did not go
    /// out; [`AppError::Store`] when the store fails.
    pub async fn set(
        &self,
        actor: &Actor,
        kind: ChannelKind,
        given: Option<&str>,
    ) -> Result<ChannelSet, AppError> {
        actor.require_person()?;
        let strategy = confirmation(kind)
            .filter(|strategy| strategy.offered(kind, &self.channels, self.link_inbox.as_ref()))
            .ok_or(AppError::ChannelUnavailable)?;
        let sender = self
            .channels
            .get(kind)
            .ok_or(AppError::ChannelUnavailable)?;
        let address = strategy.address(kind, given)?;
        let now = self.clock.now();
        let mut work = Work::begin_for(&*self.store, actor).await?;
        if let Some(retry_at) = work
            .code_drawn_at(actor.project, actor.member, kind)
            .await?
            .map(|drawn_at| drawn_at + CODE_RESEND_AFTER)
            .filter(|retry_at| now < *retry_at)
        {
            return Err(AppError::CodeTooSoon { retry_at });
        }
        let code = confirm_code(&self.tokens.generate());
        let hash = self.hasher.hash_code(&code);
        let expires_at = now + CONFIRM_FOR;
        let channel = ChannelRecord {
            member: actor.member,
            kind,
            state: ChannelState::Pending {
                address: address.clone(),
                code: hash.clone(),
                expires_at,
                tries_used: 0,
            },
            created_at: now,
        };
        work.put_channel(actor.project, &channel).await?;
        work.record_code_drawn(actor.project, actor.member, kind, now)
            .await?;
        work.delete_pending_sends_of(actor.project, actor.member, kind)
            .await?;
        let project = work.its_project().await?.slug;
        work.commit_quietly().await?;
        let handed = strategy
            .hand_out(HandOut {
                kind,
                sender,
                link_inbox: self.link_inbox.as_ref(),
                address: address.as_ref(),
                project: &project,
                code,
                expires_at,
            })
            .await;
        if handed.is_err() {
            self.forget(actor, kind, &hash).await?;
        }
        handed
    }

    /// Removes the caller's pending channel of `kind` whose code has this hash, and when that code
    /// was drawn, if it is still the one they have.
    async fn forget(
        &self,
        actor: &Actor,
        kind: ChannelKind,
        code: &TokenHash,
    ) -> Result<(), AppError> {
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let same = channel_of(&mut work, actor, kind).await?.is_some_and(|channel| {
            matches!(&channel.state, ChannelState::Pending { code: held, .. } if held == code)
        });
        if same {
            work.delete_channel(actor.project, actor.member, kind)
                .await?;
            work.forget_code_drawn(actor.project, actor.member, kind)
                .await?;
        }
        work.commit_quietly().await
    }

    /// Confirms the caller's pending channel whose code this is.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NothingToConfirm`] when no channel
    /// of the caller waits for a code at an address; [`AppError::ConfirmExpired`] for the code of
    /// a pending channel that expired, or any code when every pending channel's has;
    /// [`AppError::ConfirmWrong`] for a code that matches none, with the fewest tries left;
    /// [`AppError::ConfirmExhausted`] when that wrong code used a channel's last try;
    /// [`AppError::Store`] when the store fails.
    pub async fn confirm(&self, actor: &Actor, text: &str) -> Result<ConfirmedChannel, AppError> {
        self.confirm_waiting(actor, None, text).await
    }

    /// Confirms the caller's pending channel of this kind with the code sent there.
    ///
    /// # Errors
    /// As [`Self::confirm`], of that channel alone.
    pub async fn confirm_kind(
        &self,
        actor: &Actor,
        kind: ChannelKind,
        text: &str,
    ) -> Result<ConfirmedChannel, AppError> {
        self.confirm_waiting(actor, Some(kind), text).await
    }

    /// Confirms the pending channel whose code this is, of those of the kind `only` where it names one.
    async fn confirm_waiting(
        &self,
        actor: &Actor,
        only: Option<ChannelKind>,
        text: &str,
    ) -> Result<ConfirmedChannel, AppError> {
        actor.require_person()?;
        let now = self.clock.now();
        let hash = ConfirmCode::parse(text)
            .ok()
            .map(|code| self.hasher.hash_code(&code));
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let waiting: Vec<Waiting> = work
            .channels_of(actor.project, actor.member)
            .await?
            .into_iter()
            .filter(|channel| only.is_none_or(|kind| channel.kind == kind))
            .filter_map(Waiting::of)
            .collect();
        if waiting.is_empty() {
            return Err(AppError::NothingToConfirm);
        }
        if let Some(matched) = waiting
            .iter()
            .find(|channel| hash.as_ref() == Some(&channel.code))
        {
            decide_confirm(&matched.pending, true, now)?;
            let confirmed = ChannelRecord {
                state: ChannelState::Confirmed {
                    address: matched.address.clone(),
                    at: now,
                    signs_in: false,
                },
                ..matched.record.clone()
            };
            work.put_channel(actor.project, &confirmed).await?;
            work.commit_quietly().await?;
            return Ok(ConfirmedChannel {
                kind: matched.record.kind,
                address: matched.address.clone(),
            });
        }
        let mut fewest: Option<u32> = None;
        for channel in waiting
            .iter()
            .filter(|channel| now < channel.pending.expires_at)
        {
            let left = match decide_confirm(&channel.pending, false, now) {
                Err(ConfirmRefused::Wrong { left }) => {
                    let tried = ChannelRecord {
                        state: ChannelState::Pending {
                            address: Some(channel.address.clone()),
                            code: channel.code.clone(),
                            expires_at: channel.pending.expires_at,
                            tries_used: channel.pending.tries_used.saturating_add(1),
                        },
                        ..channel.record.clone()
                    };
                    work.put_channel(actor.project, &tried).await?;
                    left
                }
                Err(ConfirmRefused::Exhausted) => {
                    work.delete_channel(actor.project, actor.member, channel.record.kind)
                        .await?;
                    0
                }
                Err(ConfirmRefused::Expired) | Ok(()) => continue,
            };
            fewest = Some(fewest.map_or(left, |so_far| so_far.min(left)));
        }
        work.commit_quietly().await?;
        Err(match fewest {
            None => AppError::ConfirmExpired,
            Some(0) => AppError::ConfirmExhausted,
            Some(left) => AppError::ConfirmWrong { left },
        })
    }

    /// Removes the caller's channel of `kind` and every send that waited for it; answers whether
    /// there was one. It goes also where the project moved to another server: the address stays
    /// there, and its owner can still withdraw it.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::Store`] when the store fails.
    pub async fn remove(&self, actor: &Actor, kind: ChannelKind) -> Result<bool, AppError> {
        actor.require_person()?;
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let existed = work
            .delete_channel(actor.project, actor.member, kind)
            .await?;
        work.delete_pending_sends_of(actor.project, actor.member, kind)
            .await?;
        work.commit_despite_move().await?;
        Ok(existed)
    }
}

/// The caller's channel of `kind`.
async fn channel_of(
    work: &mut Work,
    actor: &Actor,
    kind: ChannelKind,
) -> Result<Option<ChannelRecord>, AppError> {
    Ok(work
        .channels_of(actor.project, actor.member)
        .await?
        .into_iter()
        .find(|channel| channel.kind == kind))
}

/// Where a channel stands, as its member sees it.
fn standing(state: &ChannelState) -> ChannelStanding {
    match state {
        ChannelState::Pending {
            address,
            expires_at,
            ..
        } => ChannelStanding::Pending {
            address: address.clone(),
            expires_at: *expires_at,
        },
        ChannelState::Confirmed {
            address,
            at,
            signs_in,
        } => ChannelStanding::Confirmed {
            address: address.clone(),
            at: *at,
            signs_in: *signs_in,
        },
        ChannelState::Broken {
            address,
            at,
            reason,
        } => ChannelStanding::Broken {
            address: address.clone(),
            at: *at,
            reason: reason.clone(),
        },
    }
}
