//! Whether a commit may be published in the place of the one that is published now.

#[cfg(test)]
#[path = "order_tests.rs"]
mod tests;

use yw_code_graph::Order;
use yw_code_model::snapshot::Revision;

/// What the commit is to the branch it is published as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Line {
    /// The branch is the default one. Its history is never rewritten without a word.
    Default,
    /// The branch is another one, and stands at the commit as far as this clone knows.
    Tip,
    /// The branch is another one, and its remote says that it stands at the commit at this moment. No
    /// newer commit of it exists then.
    Confirmed,
    /// The branch is another one, and does not stand at the commit, or it is not known whether it does.
    Passed,
}

/// Whether somebody wants the published commit replaced although the new one does not come after it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Replace {
    /// Nobody said so.
    No,
    /// A person is asked.
    Ask,
    /// This commit, and no other one.
    Named(Revision),
}

/// What becomes of a publication.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ruling {
    /// It goes on.
    Publish {
        /// Whether the commit does not come after the published one.
        out_of_order: bool,
    },
    /// A person has to say yes first.
    Ask,
    /// Nothing is published: the published commit is the newer one.
    Older,
    /// Nothing is published: the two went apart.
    Apart,
    /// Nothing is published: this clone does not know how the two stand to each other.
    Unknown,
    /// Nothing is published: another commit is published than the one that was to be replaced.
    Other,
}

/// Decides on a commit. `published` is the commit that is published now with how the new one stands to it;
/// none when there is nothing yet.
pub fn rule(published: Option<(&Revision, Order)>, line: Line, replace: &Replace) -> Ruling {
    let Some((published, order)) = published else {
        return Ruling::Publish {
            out_of_order: false,
        };
    };
    let refused = match order {
        Order::Same | Order::After => {
            return Ruling::Publish {
                out_of_order: false,
            };
        }
        Order::Before => Ruling::Older,
        Order::Apart => match line {
            Line::Default | Line::Passed => Ruling::Apart,
            Line::Tip | Line::Confirmed => Ruling::Publish { out_of_order: true },
        },
        Order::Unknown => match line {
            Line::Default | Line::Tip | Line::Passed => Ruling::Unknown,
            Line::Confirmed => Ruling::Publish { out_of_order: true },
        },
    };
    match replace {
        Replace::No => refused,
        Replace::Ask => Ruling::Ask,
        Replace::Named(named) if named == published => Ruling::Publish { out_of_order: true },
        Replace::Named(_) => Ruling::Other,
    }
}
