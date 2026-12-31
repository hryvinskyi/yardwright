//! The frame every screen of the pages is drawn in: the rail — the screens with their counts, the
//! people holding claims, the slots, the worktrees held, who is signed in — and the data attributes
//! the page's scripts read, all read once per request.
//!
//! The position in the log is read before anything the page shows, so an event that lands between
//! two reads is delivered again by the stream rather than lost. Reading the status and the
//! worktrees applies and records what time changed about them, so loading the frame writes.

use std::collections::{BTreeMap, BTreeSet};
use std::convert::Infallible;

use axum::extract::{FromRequestParts, Query};
use axum::http::request::Parts;
use serde::Deserialize;
use time::OffsetDateTime;

use yw_app::records::ToldClosed;
use yw_app::use_cases::{
    HeldItem, InboxQuery, InboxView, MeView, ProposalsGlance, RunQuestion, StatusView, UnreadNews,
    WorktreesView,
};
use yw_domain::ids::MemberId;
use yw_domain::project::ProjectSlug;
use yw_domain::worktree::HolderKind;

use crate::error::ApiError;
use crate::http::AppState;
use crate::ui::assets::BUNDLE_HASH;
use crate::ui::counted::Counted;
use crate::ui::inbox::summary::{count_unread_among_people, waiting_grants};
use crate::ui::links::{LinkContext, LinkedText, PersonView, TicketView, places};
use crate::ui::live::latest_event;
use crate::ui::look::Look;
use crate::ui::moments::{Ago, Moment, Span, moment, span};
use crate::ui::now;
use crate::ui::screen::{Screen, changed_kinds};
use crate::ui::session::UiSession;
use crate::ui::slots::{SlotRow, SlotState};
use crate::versions::RELEASE;

/// Where a page was asked for: its address with its query, and the slot the query opens in the
/// rail. A query that does not read leaves every slot closed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Here {
    address: String,
    slot: Option<String>,
}

/// The part of a page's query the frame reads.
#[derive(Debug, Deserialize)]
struct SlotQuery {
    slot: Option<String>,
}

impl Here {
    /// The page at `address`, a path of this service with its query, with no slot opened: the page a
    /// form's answer renders in place of the one that posted it.
    pub fn at(address: String) -> Self {
        Self {
            address,
            slot: None,
        }
    }
}

impl<S: Send + Sync> FromRequestParts<S> for Here {
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Infallible> {
        let slot = Query::<SlotQuery>::try_from_uri(&parts.uri)
            .ok()
            .and_then(|Query(query)| query.slot);
        let address = parts
            .uri
            .path_and_query()
            .map_or_else(|| parts.uri.path().to_owned(), ToString::to_string);
        Ok(Self { address, slot })
    }
}

/// What every screen reads once per request.
#[derive(Debug, Clone)]
pub struct Loaded {
    /// The position in the log read before everything else.
    pub after: u64,
    /// The project, the member signed in and the settings.
    pub me: MeView,
    /// The project's claims, holds, ready list and slots.
    pub status: StatusView,
    /// The conversations with messages the member has not read.
    pub unread: InboxView,
    /// How much news of the items they follow the member has not read.
    pub news: UnreadNews,
    /// The viewer's run questions, including replies awaiting pickup.
    pub questions: Vec<RunQuestion>,
    /// The candidates that were proposed for approval, as far as they concern the viewer.
    pub proposals: ProposalsGlance,
    /// The worktree holds of every member.
    pub worktrees: WorktreesView,
    /// The time the page is rendered at.
    pub now: OffsetDateTime,
}

/// The frame of a page.
#[derive(Debug, Clone)]
pub struct ShellView {
    /// The bundle directory the page loads its stylesheet and script from.
    pub assets: &'static str,
    /// The release of yw the server is.
    pub release: &'static str,
    /// The project.
    pub project: ProjectMark,
    /// The member signed in.
    pub member: MemberId,
    /// Their handle.
    pub handle: String,
    /// The session's form token.
    pub csrf: String,
    /// How the browser wants the page drawn.
    pub look: Look,
    /// The screen shown.
    pub screen: Screen,
    /// The rail.
    pub rail: RailView,
    /// The position in the log the page's script follows the stream from.
    pub after: u64,
    /// The page's own address, which reloading it asks for again.
    pub address: String,
    /// The kinds of event after which the page's script refreshes it, space separated.
    pub changed_kinds: String,
    /// Why the project can only be read, when it can.
    pub closed: Option<ClosedNotice>,
}

/// The project as every page marks it.
#[derive(Debug, Clone)]
pub struct ProjectMark {
    /// What it is called: its name, or its slug when it has none.
    pub shown: String,
    /// Its slug.
    pub slug: ProjectSlug,
    /// Its colour.
    pub colour: &'static str,
}

/// The notice of a project that can only be read.
#[derive(Debug, Clone)]
pub enum ClosedNotice {
    /// It moved to another server.
    Moved {
        /// The address of that server, when the operator gave it.
        to: Option<String>,
    },
    /// It is to be deleted.
    Ends {
        /// When it is erased.
        at: Moment,
        /// The admin who asked for it; `None` for the operator of the server.
        by: Option<String>,
        /// Whether the viewer may keep it.
        may_keep: bool,
    },
}

impl ShellView {
    /// Whether the project takes changes.
    pub const fn is_writable(&self) -> bool {
        self.closed.is_none()
    }

    /// Where a new item is written, from a screen that is not the board itself; none in a project that
    /// can only be read.
    pub fn new_item(&self) -> Option<&'static str> {
        (self.is_writable() && self.screen != Screen::Kanban).then_some("/ui/kanban?new=1")
    }

    /// The frame of a page that answers a form: the browser's address is the form's, which the
    /// page's script cannot ask for again, so no change refreshes it; the stream still tells it when
    /// the session ends.
    pub fn answering_a_form(self) -> Self {
        Self {
            changed_kinds: String::new(),
            ..self
        }
    }
}

/// The rail of a page.
#[derive(Debug, Clone)]
pub struct RailView {
    /// The screens, in order.
    pub nav: Vec<NavEntry>,
    /// Unanswered turns for the browser's optional alerts.
    pub waiting_turns: Vec<String>,
    /// The viewer, then every other member holding a claim, by handle.
    pub people: Vec<PersonRow>,
    /// The declared slots.
    pub slots: Vec<SlotView>,
    /// The worktrees held.
    pub worktrees: Vec<WorktreeView>,
}

/// A screen in the navigation.
#[derive(Debug, Clone)]
pub struct NavEntry {
    /// The screen.
    pub screen: Screen,
    /// Whether it is the screen shown.
    pub current: bool,
    /// What it counts, when it counts something.
    pub count: Option<NavCount>,
}

/// What a screen in the navigation counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavCount {
    /// So many of its things.
    Plain(usize),
    /// So many held.
    Held(usize),
    /// So many unread.
    Unread(Counted),
    /// So many waiting for a look.
    Waiting(usize),
}

/// A member in the rail.
#[derive(Debug, Clone)]
pub struct PersonRow {
    /// The member.
    pub person: PersonView,
    /// The host of their most recently renewed claim.
    pub host: Option<String>,
    /// How many live and stale claims they hold.
    pub claims: usize,
    /// How many of those are stale.
    pub silent: usize,
}

/// A slot in the rail.
#[derive(Debug, Clone)]
pub struct SlotView {
    /// Its name.
    pub name: String,
    /// Where it stands.
    pub state: SlotState,
    /// The handle of its group's holder, while it is held.
    pub holder: Option<String>,
    /// Its group's hold.
    pub hold: Option<SlotHoldView>,
    /// The handles of the members waiting, first in line first.
    pub waiting: Vec<String>,
    /// Its group's offer.
    pub offer: Option<SlotOfferView>,
    /// What its declaration says about it.
    pub note: Option<LinkedText>,
    /// The longest one hold lasts.
    pub max_hold: Span,
    /// Its group, when it has one.
    pub group: Option<String>,
    /// Whether the page's query opens it.
    pub open: bool,
}

/// The hold of a slot's group in the rail.
#[derive(Debug, Clone)]
pub struct SlotHoldView {
    /// Why it is held.
    pub purpose: LinkedText,
    /// The slot held, when it is another slot of the group.
    pub through: Option<String>,
    /// When it ends unless renewed.
    pub until: Moment,
    /// The last sign of life of what keeps it.
    pub seen: Moment,
}

/// The offer of a slot's group in the rail.
#[derive(Debug, Clone)]
pub struct SlotOfferView {
    /// The handle of the member it is offered to.
    pub member: String,
    /// When it lapses.
    pub until: Moment,
}

/// A worktree hold in the rail.
#[derive(Debug, Clone)]
pub struct WorktreeView {
    /// The worktree.
    pub worktree: String,
    /// The member whose pool it is.
    pub holder: PersonView,
    /// The host of the session that holds it.
    pub host: String,
    /// Whether one of the member's agents holds it.
    pub by_agent: bool,
    /// How long ago it was taken.
    pub age: Ago,
    /// Why.
    pub purpose: LinkedText,
    /// The item it is held for, when it names one.
    pub ticket: Option<TicketView>,
}

/// Reads what the frame of `screen` shows for the session's member, the position in the log first,
/// and the link context of the request.
///
/// # Errors
/// The answer for a use case's failure.
pub async fn load(
    state: &AppState,
    session: &UiSession,
    screen: Screen,
    here: &Here,
) -> Result<(ShellView, Loaded, LinkContext), ApiError> {
    let actor = session.actor();
    let after = latest_event(state, actor).await?;
    let me = state.app.me.execute(actor).await?;
    let status = state.app.status.execute(actor).await?;
    let unread = state
        .app
        .inbox
        .execute(
            actor,
            InboxQuery {
                unread_only: true,
                unacked: false,
                deliverable: false,
            },
        )
        .await?;
    let worktrees = state.app.worktrees.execute(actor, None).await?;
    let loaded = Loaded {
        after,
        me,
        status,
        unread,
        worktrees,
        news: state.app.news.unread(actor).await?,
        questions: if actor.role.is_person() {
            state.app.run_questions.list(actor).await?
        } else {
            Vec::new()
        },
        proposals: if actor.role.is_person() {
            state.app.proposals.glance(actor).await?
        } else {
            ProposalsGlance::default()
        },
        now: state.clock.now(),
    };
    let links = LinkContext::new(
        loaded.me.settings.clone(),
        state.ref_schemes.clone(),
        state.forges.clone(),
        places(&loaded.status),
    );
    let project = &loaded.me.project;
    let shell = ShellView {
        assets: BUNDLE_HASH,
        release: RELEASE,
        project: ProjectMark {
            shown: project.look.shown(&project.slug).to_owned(),
            slug: project.slug.clone(),
            colour: project.look.colour.as_str(),
        },
        member: loaded.me.member.id,
        handle: loaded.me.member.handle.to_string(),
        csrf: session.form_token(),
        look: session.look(),
        screen,
        rail: RailView::of(&loaded, &links, screen, here.slot.as_deref()),
        after: loaded.after,
        address: here.address.clone(),
        changed_kinds: changed_kinds(screen),
        closed: (loaded.me.closed.as_ref())
            .map(|closed| ClosedNotice::of(closed, actor.role.is_admin(), loaded.now)),
    };
    Ok((shell, loaded, links))
}

impl ClosedNotice {
    fn of(closed: &ToldClosed, may_keep: bool, now: OffsetDateTime) -> Self {
        match closed {
            ToldClosed::Moved(moved) => Self::Moved {
                to: moved.to.as_ref().map(|address| address.as_str().to_owned()),
            },
            ToldClosed::Ends { at, by } => Self::Ends {
                at: moment(*at, now),
                by: by.as_ref().map(ToString::to_string),
                may_keep,
            },
        }
    }
}

impl RailView {
    /// The rail of `screen`, with the slot `slot` open. Inbox counts what its People and News tabs
    /// count: the conversations from people holding a message the viewer has not read, whoever wrote
    /// it, and the news of the items they follow.
    fn of(loaded: &Loaded, links: &LinkContext, screen: Screen, slot: Option<&str>) -> Self {
        let status = &loaded.status;
        let held_areas: BTreeSet<_> = status.holds.iter().map(|hold| &hold.area).collect();
        let talks =
            count_unread_among_people(&loaded.unread.threads, &waiting_grants(&loaded.unread));
        let unread = Counted::from(talks) + Counted::from(loaded.news);
        let waiting_turns: Vec<_> = loaded
            .questions
            .iter()
            .filter(|q| q.answer.is_none())
            .map(|q| format!("{}:{}:{}", q.item, q.run, q.turn))
            .collect();
        let entry = |shown: Screen, count: Option<NavCount>| NavEntry {
            screen: shown,
            current: shown == screen,
            count,
        };
        // Most projects publish without candidates, and an entry that leads nowhere is in their way.
        let shows_candidates = screen == Screen::Candidates
            || loaded.proposals.has_any
            || !loaded.me.settings.recipients().is_empty();
        let mut nav = vec![
            entry(Screen::Now, Some(NavCount::Waiting(now::count(loaded)))),
            entry(Screen::Kanban, None),
            entry(Screen::Agents, None),
            entry(
                Screen::Claims,
                Some(NavCount::Plain(status.live.len() + status.stale.len())),
            ),
            entry(
                Screen::Queue,
                Some(NavCount::Plain(status.ready.ready.len())),
            ),
            entry(Screen::Areas, Some(NavCount::Held(held_areas.len()))),
            entry(
                Screen::Candidates,
                Some(NavCount::Waiting(loaded.proposals.waiting.len())),
            ),
            entry(Screen::Inbox, Some(NavCount::Unread(unread))),
            entry(
                Screen::Questions,
                Some(NavCount::Waiting(waiting_turns.len())),
            ),
        ];
        nav.retain(|one| one.screen != Screen::Candidates || shows_candidates);
        Self {
            nav,
            waiting_turns,
            people: people(loaded),
            slots: status
                .slots
                .iter()
                .map(|line| {
                    let row = SlotRow::of(line);
                    SlotView {
                        open: slot == Some(row.name.as_str()),
                        state: row.state,
                        holder: row.holder,
                        hold: row.hold.map(|hold| SlotHoldView {
                            purpose: LinkedText::of(&hold.purpose, None, links),
                            through: hold.through,
                            until: moment(hold.until, loaded.now),
                            seen: moment(hold.last_seen, loaded.now),
                        }),
                        waiting: row.waiting,
                        offer: row.offer.map(|offer| SlotOfferView {
                            member: offer.member,
                            until: moment(offer.until, loaded.now),
                        }),
                        note: row.note.map(|note| LinkedText::of(&note, None, links)),
                        max_hold: span(line.spec.max_hold),
                        group: row.group,
                        name: row.name,
                    }
                })
                .collect(),
            worktrees: loaded
                .worktrees
                .board
                .iter()
                .map(|hold| WorktreeView {
                    worktree: hold.worktree.to_string(),
                    holder: PersonView::of(&hold.member),
                    host: hold.host.to_string(),
                    by_agent: hold.holder == HolderKind::Agent,
                    age: moment(hold.since, loaded.now).ago,
                    purpose: LinkedText::of(hold.purpose.as_str(), None, links),
                    ticket: hold.item.map(|item| TicketView::of_item(item, links)),
                })
                .collect(),
        }
    }
}

/// One member's claims, counted.
#[derive(Debug, Default)]
struct Tally {
    claims: usize,
    silent: usize,
    latest: Option<(OffsetDateTime, String)>,
}

impl Tally {
    fn count(&mut self, held: &HeldItem, stale: bool) {
        let claim = &held.claim.claim;
        self.claims += 1;
        self.silent += usize::from(stale);
        if self
            .latest
            .as_ref()
            .is_none_or(|(renewed, _)| claim.renewed_at > *renewed)
        {
            self.latest = Some((claim.renewed_at, claim.host.to_string()));
        }
    }
}

/// The viewer, then every other member holding a live or stale claim, by handle.
fn people(loaded: &Loaded) -> Vec<PersonRow> {
    let mut tallies: BTreeMap<_, Tally> = BTreeMap::new();
    let claims = (loaded.status.live.iter().map(|held| (held, false)))
        .chain(loaded.status.stale.iter().map(|held| (held, true)));
    for (held, stale) in claims {
        tallies
            .entry(held.claim.holder.clone())
            .or_default()
            .count(held, stale);
    }
    let viewer = &loaded.me.member.handle;
    let mine = tallies.remove(viewer).unwrap_or_default();
    std::iter::once((viewer.clone(), mine))
        .chain(tallies)
        .map(|(handle, tally)| PersonRow {
            person: PersonView::of(&handle),
            host: tally.latest.map(|(_, host)| host),
            claims: tally.claims,
            silent: tally.silent,
        })
        .collect()
}
