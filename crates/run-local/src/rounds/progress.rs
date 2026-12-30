//! What a run's work is kept as between its rounds: the run itself, and what its implementer last said.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use yw_run::sessions::{RunSessions, SessionNumber};
use yw_run::{AgentSession, Report, Run};

use super::going_back::Landed;
use super::named::{CaptionedView, known_views};
use crate::launch::Outcome;
use crate::settings::ViewCommand;
use crate::views::Pictures;

/// A run, and what its work needs that the run's rules do not.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Progress {
    /// The run.
    pub run: Run,
    /// The implementer's session, which every fix round goes on with.
    pub session: Option<AgentSession>,
    /// The sessions of the run, as its person is told of them; `None` until its own agent is first
    /// started, in a run whose agents an older yw started, and where no report can name the agent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sessions: Option<RunSessions>,
    /// What the agent's program told of each session that the run is not in now. A run that goes back can
    /// go on in one of them, and a program counts the cost of a session from its beginning.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub left: BTreeMap<SessionNumber, AgentSession>,
    /// Where the last return left the files; `None` while the run never went back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub landed: Option<Landed>,
    /// The line it last named the whole change by.
    #[serde(default)]
    pub title: String,
    /// Why it last said the change is made; empty when that answer gave no reason.
    #[serde(default)]
    pub why: String,
    /// What it last said a person who uses the project gets; empty when that answer named nothing.
    #[serde(default)]
    pub changes: Vec<String>,
    /// What the implementer last said the change does.
    pub summary: String,
    /// The choices it said it made where the item left one open.
    #[serde(default)]
    pub assumptions: Vec<String>,
    /// What it last said to those who run the work, which no reader of the repository is shown.
    #[serde(default)]
    pub reply: String,
    /// How many of its closing answers were taken, each with a reply of its own. A reply can repeat the
    /// words of the one before.
    #[serde(default)]
    pub replies: u32,
    /// How many reviews of its work were taken. A review can repeat the one before word for word.
    #[serde(default)]
    pub reviews: u32,
    /// Whether the implementer was given a template for the text of pull requests, which it fills
    /// with its summary; `None` in a journal from before that was written down, and until the first
    /// round.
    #[serde(default)]
    pub by_template: Option<bool>,
    /// The pictures taken of the views before the work and after it.
    #[serde(default, skip_serializing_if = "Pictures::is_empty")]
    pub pictures: Pictures,
    /// The views it last said show the change, of those that the settings have: each once, in its
    /// order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub views: Vec<CaptionedView>,
    /// Why it last said there is nothing to see of the change; empty beside a view.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub no_views: String,
}

impl Progress {
    /// `run` before any agent worked on it.
    pub fn of(run: Run) -> Self {
        Self {
            run,
            session: None,
            sessions: None,
            left: BTreeMap::new(),
            landed: None,
            title: String::new(),
            why: String::new(),
            changes: Vec::new(),
            summary: String::new(),
            assumptions: Vec::new(),
            reply: String::new(),
            replies: 0,
            reviews: 0,
            by_template: None,
            pictures: Pictures::default(),
            views: Vec::new(),
            no_views: String::new(),
        }
    }

    /// Takes over what the implementer's program told of its session, whatever comes of the work.
    pub(super) fn measure(&mut self, outcome: &Outcome) {
        if let (Some(sessions), Some(answer)) = (&mut self.sessions, outcome.answer()) {
            sessions.measure(answer.context, answer.shortened);
        }
    }

    /// Takes what `report` says to those who run the work, whatever becomes of the rest of it.
    pub(super) fn hear(&mut self, report: &Report) {
        self.reply.clone_from(&report.reply);
        self.replies = self.replies.saturating_add(1);
    }

    /// Takes over how `report` tells the whole change, in place of all an earlier one told of it. Of
    /// the views it names those count that are among `known`, and why there is nothing to see only
    /// when none is left and there was one to name.
    pub(super) fn tell(&mut self, report: Report, known: &[ViewCommand]) {
        self.title = report.title;
        self.why = report.why;
        self.changes = report.changes;
        self.summary = report.summary;
        self.assumptions = report.assumptions;
        self.views = known_views(report.views, known);
        self.no_views = if self.views.is_empty() && !known.is_empty() {
            report.no_views
        } else {
            String::new()
        };
    }
}
