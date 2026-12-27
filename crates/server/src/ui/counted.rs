//! How many of its things a tab or a screen counts, when counting may have stopped early.

use std::fmt;
use std::ops::Add;

use yw_app::use_cases::UnreadNews;

/// How many were counted, and whether there are more: `12`, `99+`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Counted {
    /// How many were counted.
    pub count: usize,
    /// Whether there are more than that.
    pub more: bool,
}

impl From<usize> for Counted {
    fn from(count: usize) -> Self {
        Self { count, more: false }
    }
}

impl From<UnreadNews> for Counted {
    fn from(news: UnreadNews) -> Self {
        Self {
            count: news.count,
            more: news.more,
        }
    }
}

impl Add for Counted {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self {
            count: self.count + other.count,
            more: self.more || other.more,
        }
    }
}

impl fmt::Display for Counted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let more = if self.more { "+" } else { "" };
        write!(f, "{}{more}", self.count)
    }
}
