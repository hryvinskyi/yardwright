//! Questions to the files of a checkout: one way from the question to the answer, whoever asks it.

use std::sync::OnceLock;
use std::time::{Duration, Instant};

use yw_code_graph::{Asking, Graph, Limits, Result, View};
use yw_code_model::answer::{Continuation, Exploration, Impact};
use yw_code_model::gaps::StopReason;
use yw_code_model::reader::Budget;

use super::based::{Based, based};

/// Whether nobody waits for an answer any more.
pub type GivenUp = dyn Fn() -> bool + Send + Sync;

/// What a change is compared with, unless it is said otherwise.
pub const HEAD: &str = "HEAD";

/// Somebody waits for the answer to its end.
pub const AWAITED: &GivenUp = &|| false;

/// A budget of time. It begins when it is first asked, so that reading the files of a large checkout
/// before that takes nothing of it. It ends at once when nobody waits for the answer any more.
pub struct Patience<'a> {
    most: Duration,
    began: OnceLock<Instant>,
    given_up: &'a GivenUp,
}

impl<'a> Patience<'a> {
    pub const fn new(most: Duration, given_up: &'a GivenUp) -> Self {
        Self {
            most,
            began: OnceLock::new(),
            given_up,
        }
    }
}

impl Budget for Patience<'_> {
    fn stop(&self) -> Option<StopReason> {
        let began = self.began.get_or_init(Instant::now);
        let is_over = (self.given_up)() || began.elapsed() >= self.most;
        is_over.then_some(StopReason::Time)
    }
}

/// How a question to the files of a checkout is asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalAsk {
    /// Which files answer.
    pub view: View,
    /// The size of one part of the answer.
    pub limits: Limits,
    /// Where to go on, as the part before this one said.
    pub more: Option<Continuation>,
    /// Whether the code of the first definitions is given too.
    pub texts: bool,
    /// Whether the allowed programs are asked about what the code leaves open.
    pub verify: bool,
    /// How long the question is worked on.
    pub most: Duration,
}

impl LocalAsk {
    /// What stands around the definitions that `query` names.
    ///
    /// # Errors
    /// [`yw_code_graph::Error`] when the files cannot be read or the question has no answer.
    pub fn explore(
        &self,
        graph: &Graph,
        query: &str,
        given_up: &GivenUp,
    ) -> Result<Based<Exploration>> {
        self.asked(given_up, |asking| {
            based(graph, &self.view, graph.explore(&self.view, query, asking)?)
        })
    }

    /// What changed since `base`, by any name that Git has for a commit, and who depends on it.
    ///
    /// # Errors
    /// As [`explore`](Self::explore).
    pub fn impact(&self, graph: &Graph, base: &str, given_up: &GivenUp) -> Result<Based<Impact>> {
        self.asked(given_up, |asking| {
            based(graph, &self.view, graph.impact(base, &self.view, asking)?)
        })
    }

    fn asked<T>(&self, given_up: &GivenUp, ask: impl FnOnce(&Asking<'_>) -> T) -> T {
        let patience = Patience::new(self.most, given_up);
        // The answer that follows the word of the programs has a time of its own.
        let again = Patience::new(self.most, given_up);
        let programs = Patience::new(Duration::MAX, given_up);
        ask(&Asking {
            limits: self.limits,
            budget: &patience,
            more: self.more.as_ref(),
            texts: self.texts,
            verify: self.verify.then_some(&again as &dyn Budget),
            asks_until: &programs,
            ..Asking::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use std::thread::sleep;

    use super::*;

    #[test]
    fn the_time_of_a_question_begins_with_the_work_on_it() {
        let patience = Patience::new(Duration::from_millis(200), AWAITED);
        sleep(Duration::from_millis(250));
        assert_eq!(patience.stop(), None);
        sleep(Duration::from_millis(250));
        assert_eq!(patience.stop(), Some(StopReason::Time));
    }

    #[test]
    fn a_question_that_nobody_waits_for_has_no_time_left() {
        let patience = Patience::new(Duration::MAX, &|| true);
        assert_eq!(patience.stop(), Some(StopReason::Time));
    }
}
