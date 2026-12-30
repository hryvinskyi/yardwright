//! The rows of Inbox's News tab: who did what to an item the viewer follows, newest first.

use yw_app::named::ItemName;
use yw_app::use_cases::{NewsEntry, NewsList};
use yw_domain::ids::EventId;
use yw_domain::program::Sender;

use crate::ui::inbox::list::Mailbox;
use crate::ui::inbox::marking::Marking;
use crate::ui::inbox::query::ListQuery;
use crate::ui::language::event_words;
use crate::ui::links::{PersonView, TicketView};
use crate::ui::matching::matches;
use crate::ui::moments::{Moment, moment};
use crate::ui::screen::Screen;

/// The news as the tab lists it.
#[derive(Debug)]
pub(crate) struct NewsRows {
    /// What matches the text.
    pub(crate) rows: Vec<NewsRow>,
    /// The button above the rows; `None` when it would mark nothing.
    pub(crate) marking: Option<Marking>,
    /// Whether there is older news than was read for the list.
    pub(crate) more: bool,
}

/// One piece of news.
#[derive(Debug)]
pub(crate) struct NewsRow {
    /// The event it tells.
    pub(crate) event: EventId,
    /// Who did it; `None` for what a merge, the tracker or yw itself did.
    pub(crate) who: Option<PersonView>,
    /// What was done, after who did it.
    pub(crate) words: String,
    /// The title of the item.
    pub(crate) title: String,
    /// The address of the item's window.
    pub(crate) href: String,
    /// The item's ticket.
    pub(crate) ticket: TicketView,
    /// The ticket of the other item it names, when it names one.
    pub(crate) other: Option<TicketView>,
    /// When it happened.
    pub(crate) at: Moment,
    /// Whether the viewer read it.
    pub(crate) read: bool,
}

/// The news that matches the text: by who did it, what was done, the item's title and either
/// ticket.
pub(crate) fn news(mail: &Mailbox<'_>, query: &ListQuery) -> NewsRows {
    let Some(list) = mail.news else {
        return NewsRows {
            rows: Vec::new(),
            marking: None,
            more: false,
        };
    };
    let rows: Vec<NewsRow> = (list.news.iter())
        .map(|entry| row(entry, mail))
        .filter(|row| matches(&query.q, &row.text()))
        .collect();
    let marking = (list.through)
        .filter(|_| mail.unread_news.count > 0)
        .and_then(|through| marking(&rows, list, through));
    NewsRows {
        rows,
        marking,
        more: list.more,
    }
}

/// What the button above `rows` marks: never news that the page leaves out while it shows some that
/// is unread. Older news than a list holds is marked by a button that says so, once all it shows is
/// read.
fn marking(rows: &[NewsRow], list: &NewsList, through: EventId) -> Option<Marking> {
    let narrowed = rows.len() < list.news.len();
    let up_to = |label| Marking {
        label,
        fields: vec![("through", through.to_string())],
    };
    if !narrowed && !list.more {
        return Some(up_to(tr!("Mark all as read")));
    }
    let unread: Vec<String> = (rows.iter().filter(|row| !row.read))
        .map(|row| row.event.to_string())
        .collect();
    if !unread.is_empty() {
        return Some(Marking {
            label: tr!("Mark these as read"),
            fields: vec![("events", unread.join(","))],
        });
    }
    (!narrowed).then(|| up_to(tr!("Mark older news as read")))
}

fn row(entry: &NewsEntry, mail: &Mailbox<'_>) -> NewsRow {
    let event = &entry.event;
    let ticket = |item: &ItemName| TicketView::of(item.id, item.external_ref.as_ref(), mail.links);
    NewsRow {
        event: event.event.id,
        who: entry.by.as_ref().map(PersonView::of),
        words: event_words(&event.event.kind, &event.members),
        title: entry.item.title.to_string(),
        href: format!("{}/items/{}", Screen::Kanban.path(), entry.item.id),
        ticket: ticket(&entry.item),
        other: entry.other.as_ref().map(ticket),
        at: moment(event.event.at, mail.now),
        read: entry.read,
    }
}

impl NewsRow {
    fn text(&self) -> String {
        let who = self
            .who
            .as_ref()
            .map_or(Sender::Program, |who| Sender::Member(&who.handle));
        let other = self.other.as_ref().map(|other| other.title.as_str());
        [
            who.to_string().as_str(),
            &self.words,
            &self.title,
            &self.ticket.title,
            other.unwrap_or_default(),
        ]
        .join(" ")
    }
}
