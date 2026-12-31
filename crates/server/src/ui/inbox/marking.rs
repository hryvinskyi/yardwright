//! The button above a list that marks what it shows as read, and what it marks in the tabs of
//! conversations.

use std::collections::BTreeSet;

use yw_app::named::NamedSummary;
use yw_domain::ids::{MessageId, ThreadId};

use crate::ui::inbox::list::Tab;
use crate::ui::inbox::summary::ConversationSummary;
use crate::ui::matching::matches;

/// The button: what it says, and the fields of its form that name what it marks, each with its value.
#[derive(Debug)]
pub(crate) struct Marking {
    pub(crate) label: &'static str,
    pub(crate) fields: Vec<(&'static str, String)>,
}

/// The conversations a tab shows that hold a message the viewer has not read.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Unread {
    pub(crate) threads: BTreeSet<ThreadId>,
    /// The message stored in them last: what arrives after the page was read is stored after it.
    pub(crate) through: MessageId,
}

impl Unread {
    /// What `tab` shows of the conversations `talks`, narrowed to the text `q`; `waiting` are those
    /// of the grant requests waiting for the viewer's decision. `None` when nothing it shows is
    /// unread, and for a tab whose conversations are not marked together.
    pub(crate) fn of<'a>(
        tab: &Tab,
        q: &str,
        talks: impl Iterator<Item = (&'a NamedSummary, &'a ConversationSummary)>,
        waiting: &BTreeSet<ThreadId>,
    ) -> Option<Self> {
        let shown: Vec<&NamedSummary> = talks
            .filter(|(named, summary)| {
                named.unread > 0
                    && tab.marked_together
                    && tab.owns(named, waiting)
                    && matches(q, &summary.text())
            })
            .map(|(named, _)| named)
            .collect();
        Some(Self {
            through: shown.iter().filter_map(|named| named.last_message).max()?,
            threads: (shown.iter()).map(|named| named.thread.record.id).collect(),
        })
    }

    /// The button of a list narrowed to the text `q`. Its form names the conversations too: one that
    /// comes to the tab after the page was read can hold older messages than the last of the page.
    pub(crate) fn marking(&self, q: &str) -> Marking {
        let threads: Vec<String> = self.threads.iter().map(ThreadId::to_string).collect();
        Marking {
            label: if q.trim().is_empty() {
                tr!("Mark all as read")
            } else {
                tr!("Mark these as read")
            },
            fields: vec![
                ("through", self.through.to_string()),
                ("threads", threads.join(",")),
            ],
        }
    }
}
