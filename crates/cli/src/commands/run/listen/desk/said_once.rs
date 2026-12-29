//! Why something cannot be shown to a page, which asks for it again and again.

/// The reason that the terminal said last.
#[derive(Debug, Default)]
pub(super) struct SaidOnce(Option<String>);

impl SaidOnce {
    /// The `news` of an answer, unless they are the reason why something `is_closed` and the terminal said
    /// that last.
    pub(super) fn unless_said(&mut self, is_closed: bool, news: Option<String>) -> Option<String> {
        let reason = news.clone().filter(|_| is_closed);
        let is_said = reason.is_some() && reason == self.0;
        self.0 = reason;
        news.filter(|_| !is_said)
    }
}
