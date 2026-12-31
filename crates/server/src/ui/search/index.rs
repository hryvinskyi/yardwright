//! What the search finds: one entry for each thing of the project a person may look for — a claim,
//! a pull request, a ticket of the queue, a branch, an area, a member, a conversation, a slot — with
//! the words it is shown with, the text a query is matched against, and where it leads, built from
//! what the use cases answered for the request.

use std::collections::{BTreeMap, BTreeSet};

use time::OffsetDateTime;

use yw_app::named::NamedSummary;
use yw_app::records::MemberRecord;
use yw_app::use_cases::StatusView;
use yw_domain::forge::ForgeRegistry;
use yw_domain::handle::Handle;
use yw_domain::ids::ItemId;
use yw_domain::radar::{BranchName, OverlapKind};
use yw_domain::repo::RepoId;
use yw_domain::review::PrRef;
use yw_domain::settings::ProjectSettings;

use crate::percent::query_value;
use crate::ui::areas::held_by;
use crate::ui::claims::view::{ClaimView, Scene};
use crate::ui::inbox::summary::ConversationSummary;
use crate::ui::links::{
    AreaView, BranchView, LinkContext, PersonView, PullRequestView, TicketView,
};
use crate::ui::matching::number;
use crate::ui::moments::moment;
use crate::ui::queue::view::queue_items;
use crate::ui::slots::SlotRow;

/// What kind of thing an entry is; the order of the kinds is the order the search lists them in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Kind {
    /// A live or stale claim.
    Claims,
    /// A pull request of a claim in review, or a merged one that moved the base under claims.
    PullRequests,
    /// A ticket waiting in the queue.
    QueueTickets,
    /// A branch claims recorded.
    Branches,
    /// A declared area.
    Areas,
    /// A member.
    People,
    /// A conversation.
    Conversations,
    /// A declared slot.
    Slots,
}

impl Kind {
    /// Every kind, in the order the search lists them in.
    pub(crate) const ALL: [Self; 8] = [
        Self::Claims,
        Self::PullRequests,
        Self::QueueTickets,
        Self::Branches,
        Self::Areas,
        Self::People,
        Self::Conversations,
        Self::Slots,
    ];

    /// The heading the kind's hits are listed under.
    pub(crate) fn heading(self) -> &'static str {
        match self {
            Self::Claims => tr!("Claims"),
            Self::PullRequests => tr!("Pull requests"),
            Self::QueueTickets => tr!("Tickets in the queue"),
            Self::Branches => tr!("Branches"),
            Self::Areas => tr!("Areas"),
            Self::People => tr!("People"),
            Self::Conversations => tr!("Conversations"),
            Self::Slots => tr!("Slots"),
        }
    }

    /// The name the kind's heading is identified by in the markup.
    pub(crate) const fn code(self) -> &'static str {
        match self {
            Self::Claims => "claims",
            Self::PullRequests => "pull-requests",
            Self::QueueTickets => "queue",
            Self::Branches => "branches",
            Self::Areas => "areas",
            Self::People => "people",
            Self::Conversations => "conversations",
            Self::Slots => "slots",
        }
    }
}

/// One thing the search can find.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Entry {
    /// What kind of thing it is.
    pub(crate) kind: Kind,
    /// How a hit names it.
    pub(crate) title: String,
    /// The line under its name.
    pub(crate) sub: String,
    /// What a query is matched against.
    pub(crate) text: String,
    /// The number of its ticket or pull request, which a query of one number ranks first.
    pub(crate) number: Option<u64>,
    /// Its page in this service.
    pub(crate) here: String,
    /// Its page outside this service, and what that page's owner is called.
    pub(crate) out: Option<(String, &'static str)>,
}

/// What the entries are built from: the answers of the use cases for one request.
pub(crate) struct Sources<'a> {
    /// The project's claims, holds, queue, slots and overlaps.
    pub(crate) status: &'a StatusView,
    /// The project's settings.
    pub(crate) settings: &'a ProjectSettings,
    /// The member signed in.
    pub(crate) viewer: &'a Handle,
    /// The members of the project.
    pub(crate) members: &'a [MemberRecord],
    /// The conversations the viewer can read.
    pub(crate) threads: &'a [NamedSummary],
    /// The time the answer is rendered at.
    pub(crate) now: OffsetDateTime,
    /// How the references link.
    pub(crate) links: &'a LinkContext,
    /// The forges the deployment knows.
    pub(crate) forges: &'a ForgeRegistry,
}

/// The sources with the views of the claims, which several kinds read.
struct Corpus<'a> {
    sources: &'a Sources<'a>,
    claims: Vec<ClaimView>,
}

/// Builds the entries of one or more kinds, each kind's in the order it lists them.
type Builder = fn(&Corpus<'_>) -> Vec<Entry>;

/// The builders of every kind.
const BUILDERS: [Builder; 9] = [
    claims,
    pull_requests_in_review,
    merged_pull_requests,
    queue_tickets,
    branches,
    areas,
    people,
    conversations,
    slots,
];

/// Every entry of the sources.
pub(crate) fn entries(sources: &Sources<'_>) -> Vec<Entry> {
    let scene = Scene {
        status: sources.status,
        viewer: sources.viewer,
        now: sources.now,
        stale_after: sources.settings.stale_after(),
        links: sources.links,
    };
    let corpus = Corpus {
        sources,
        claims: sources
            .status
            .live
            .iter()
            .chain(&sources.status.stale)
            .map(|held| ClaimView::of(held, &scene))
            .collect(),
    };
    BUILDERS.iter().flat_map(|build| build(&corpus)).collect()
}

/// The number a ticket's full name ends in, after its last `#`.
fn ticket_number(ticket: &TicketView) -> Option<u64> {
    ticket
        .title
        .rsplit_once('#')
        .and_then(|(_, tail)| number(tail))
}

/// The tracker's page of a ticket whose name leads into this service.
fn tracker(ticket: &TicketView) -> Option<(String, &'static str)> {
    ticket
        .out
        .as_ref()
        .map(|link| (link.href.clone(), ticket.out_name))
}

/// The forge's page of a pull request whose name leads into this service.
fn forge_page(pr: &PullRequestView) -> Option<(String, &'static str)> {
    pr.out
        .as_ref()
        .map(|beside| (beside.link.href.clone(), beside.name))
}

/// One entry per live or stale claim.
fn claims(corpus: &Corpus<'_>) -> Vec<Entry> {
    corpus
        .claims
        .iter()
        .map(|claim| Entry {
            kind: Kind::Claims,
            title: format!("{}  {}", claim.ticket.title, claim.title.plain()),
            sub: format!(
                "{} · {} · {}",
                claim.holder.handle,
                claim.activity.words(),
                tr!("held {ago}", ago = claim.claimed.ago.words())
            ),
            text: claim.text(),
            number: ticket_number(&claim.ticket),
            here: format!("/ui/items/{}", claim.id),
            out: tracker(&claim.ticket),
        })
        .collect()
}

/// One entry per pull request of a claim in review.
fn pull_requests_in_review(corpus: &Corpus<'_>) -> Vec<Entry> {
    corpus
        .claims
        .iter()
        .flat_map(|claim| {
            claim.prs.iter().map(move |pr| Entry {
                kind: Kind::PullRequests,
                title: format!("PR {}", pr.title),
                sub: format!(
                    "{} · {}",
                    tr!("in review for {ticket}", ticket = claim.ticket.title),
                    claim.holder.handle
                ),
                text: format!(
                    "pr pull {} {} {}",
                    pr.title,
                    claim.ticket.title,
                    claim.title.plain()
                ),
                number: pr.title.rsplit_once('#').and_then(|(_, tail)| number(tail)),
                here: format!("/ui/claims/{}", claim.id),
                out: forge_page(pr),
            })
        })
        .collect()
}

/// One entry per merged pull request that moved the base under live claims, with how many.
fn merged_pull_requests(corpus: &Corpus<'_>) -> Vec<Entry> {
    let sources = corpus.sources;
    let mut merged: BTreeMap<&PrRef, (BTreeSet<ItemId>, Option<PullRequestView>)> = BTreeMap::new();
    for named in &sources.status.overlaps {
        let overlap = &named.overlap;
        let Some(pr) = overlap.pr() else { continue };
        if overlap.kind() != OverlapKind::MainMoved {
            continue;
        }
        let item_repo = named
            .items
            .iter()
            .find_map(|(item, _)| item.external_ref.as_ref())
            .and_then(|external| sources.links.repository_of(external));
        let here = format!("/ui/claims?q={}", query_value(&pr.to_string()));
        let entry = merged.entry(pr).or_insert((BTreeSet::new(), None));
        entry.0.extend(overlap.items().iter().copied());
        if entry.1.is_none() {
            entry.1 = Some(PullRequestView::of(
                pr,
                Some(here),
                item_repo.as_ref(),
                sources.links,
            ));
        }
    }
    merged
        .into_iter()
        .filter_map(|(pr, (claims, view))| {
            let view = view?;
            Some(Entry {
                kind: Kind::PullRequests,
                title: format!("PR {}", view.title),
                sub: tr_count!(
                    "merged · moved the base under 1 claim",
                    "merged · moved the base under {count} claims",
                    claims.len()
                ),
                text: format!("pr pull merged {}", view.title),
                number: Some(pr.number()),
                out: forge_page(&view),
                here: view.main.href,
            })
        })
        .collect()
}

/// One entry per ticket of the queue: the ready ones, then the others it lists.
fn queue_tickets(corpus: &Corpus<'_>) -> Vec<Entry> {
    let sources = corpus.sources;
    queue_items(sources.status, sources.links)
        .iter()
        .map(|item| {
            let title = item.title.plain();
            Entry {
                kind: Kind::QueueTickets,
                title: format!("{}  {title}", item.ticket.title),
                sub: format!(
                    "{} · P{}",
                    if item.is_ready() {
                        tr!("ready")
                    } else {
                        tr!("not ready")
                    },
                    item.priority
                ),
                text: std::iter::once(item.ticket.title.as_str())
                    .chain(std::iter::once(title.as_str()))
                    .chain(item.areas.iter().map(|area| area.full.as_str()))
                    .collect::<Vec<_>>()
                    .join(" "),
                number: ticket_number(&item.ticket),
                here: format!("/ui/items/{}", item.id),
                out: tracker(&item.ticket),
            }
        })
        .collect()
}

/// One entry per branch a live or stale claim recorded in a repository, with the tickets of the
/// claims that recorded it.
fn branches(corpus: &Corpus<'_>) -> Vec<Entry> {
    let sources = corpus.sources;
    let mut seen: Vec<((&RepoId, &BranchName), Vec<&str>)> = Vec::new();
    for (held, claim) in sources
        .status
        .live
        .iter()
        .chain(&sources.status.stale)
        .zip(&corpus.claims)
    {
        for recorded in held.claim.claim.branch_names() {
            match seen.iter_mut().find(|(key, _)| *key == recorded) {
                Some((_, tickets)) => tickets.push(&claim.ticket.title),
                None => seen.push((recorded, vec![&claim.ticket.title])),
            }
        }
    }
    seen.into_iter()
        .map(|((repo, branch), tickets)| {
            let view = BranchView::of(repo, branch, sources.links);
            let forge = sources
                .settings
                .repo(repo)
                .and_then(|spec| spec.remote.as_ref())
                .and_then(|remote| sources.forges.of(remote))
                .map(|forge| forge.name());
            Entry {
                kind: Kind::Branches,
                sub: tr!("recorded on {tickets}", tickets = tickets.join(", ")),
                text: format!("branch {repo} {}", view.label),
                number: None,
                here: format!("/ui/claims?q={}", query_value(&view.label)),
                out: forge
                    .filter(|_| view.main.outside)
                    .map(|name| (view.main.href.clone(), name)),
                title: view.label,
            }
        })
        .collect()
}

/// One entry per declared area, with who holds it for which tickets.
fn areas(corpus: &Corpus<'_>) -> Vec<Entry> {
    let sources = corpus.sources;
    sources
        .settings
        .repos()
        .iter()
        .flat_map(|repo| {
            repo.areas.iter().map(move |declared| {
                let qualified = repo.qualify(&declared.name);
                let view = AreaView::of(&qualified);
                let holds: Vec<_> = sources
                    .status
                    .holds
                    .iter()
                    .filter(|hold| hold.area == qualified)
                    .collect();
                let tickets: Vec<(&str, String)> = holds
                    .iter()
                    .map(|hold| {
                        (
                            hold.holder.as_str(),
                            TicketView::of_item(hold.item, sources.links).title,
                        )
                    })
                    .collect();
                let sub = held_by(
                    tickets
                        .iter()
                        .map(|(holder, ticket)| (*holder, ticket.as_str())),
                )
                .map_or_else(
                    || tr!("free").to_owned(),
                    |who| tr!("held by {holders}", holders = who),
                );
                Entry {
                    kind: Kind::Areas,
                    sub,
                    text: std::iter::once(format!("area {}", view.full))
                        .chain(declared.paths.iter().map(|glob| glob.as_str().to_owned()))
                        .collect::<Vec<_>>()
                        .join(" "),
                    number: None,
                    here: view.href,
                    out: None,
                    title: view.full,
                }
            })
        })
        .collect()
}

/// One entry per person, with how many live and stale claims they hold; an integration account
/// holds none and is not listed.
fn people(corpus: &Corpus<'_>) -> Vec<Entry> {
    corpus
        .sources
        .members
        .iter()
        .filter(|member| member.role.is_person())
        .map(|member| {
            let person = PersonView::of(&member.handle);
            let held = corpus
                .claims
                .iter()
                .filter(|claim| claim.holder.handle == person.handle)
                .count();
            Entry {
                kind: Kind::People,
                sub: tr_count!("1 claim", "{count} claims", held),
                text: format!("person {}", person.handle),
                number: None,
                here: person.href,
                out: None,
                title: person.handle,
            }
        })
        .collect()
}

/// One entry per conversation the viewer can read, newest activity first.
fn conversations(corpus: &Corpus<'_>) -> Vec<Entry> {
    let sources = corpus.sources;
    sources
        .threads
        .iter()
        .map(|summary| {
            let conversation = ConversationSummary::of(summary, sources.links);
            let author = conversation.sender().to_string();
            let to = conversation.recipients.as_ref().map_or_else(
                || tr!("everyone").to_owned(),
                |people| {
                    people
                        .iter()
                        .map(|person| person.handle.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                },
            );
            Entry {
                kind: Kind::Conversations,
                title: conversation.subject.subject.plain(),
                sub: format!(
                    "{} · {}",
                    tr!("{author} to {people}", author = author, people = to),
                    moment(conversation.last_at, sources.now).clock
                ),
                text: conversation.text(),
                number: None,
                here: conversation.subject.href.clone(),
                out: None,
            }
        })
        .collect()
}

/// One entry per declared slot, with who holds it.
fn slots(corpus: &Corpus<'_>) -> Vec<Entry> {
    let sources = corpus.sources;
    sources
        .status
        .slots
        .iter()
        .map(|line| {
            let row = SlotRow::of(line);
            Entry {
                kind: Kind::Slots,
                sub: row.holder.map_or_else(
                    || tr!("free").to_owned(),
                    |holder| tr!("held by {holders}", holders = holder),
                ),
                text: format!("slot {} {}", row.name, row.note.unwrap_or_default()),
                number: None,
                here: format!("/ui/?slot={}", query_value(&row.name)),
                out: None,
                title: row.name,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_kinds_are_listed_in_their_fixed_order_each_with_its_own_name() {
        let mut sorted = Kind::ALL;
        sorted.sort();
        assert_eq!(sorted, Kind::ALL);
        let headings: Vec<&str> = Kind::ALL.iter().map(|kind| kind.heading()).collect();
        assert_eq!(
            headings,
            [
                "Claims",
                "Pull requests",
                "Tickets in the queue",
                "Branches",
                "Areas",
                "People",
                "Conversations",
                "Slots"
            ]
        );
        let codes: std::collections::BTreeSet<&str> =
            Kind::ALL.iter().map(|kind| kind.code()).collect();
        assert_eq!(codes.len(), Kind::ALL.len());
    }
}
