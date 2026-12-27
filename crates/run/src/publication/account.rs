//! What a person reads of the work: its name, its story and the account of it, in words fit for
//! everybody who can read the repository.

use std::fmt::Write as _;

use serde::{Deserialize, Serialize};
use yw_domain::ids::ItemId;
use yw_domain::run::story::{Story, cut_at_word, plain_line};
use yw_domain::run::view::{After, Picture, ShownView, ViewName};

use super::markdown;
use super::public::{public_answer, public_line, public_text, public_title, without_directories};
use crate::report::Report;

/// The heading over the choices of the implementer.
const CHOICES: &str = "Choices the item left open";

/// What the work is, in the words of its item and its implementer, fit for everybody who can read
/// the repository.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    /// The line that names the work, when it can stand as a pull request's title.
    pub title: Option<String>,
    /// What changed and why.
    pub summary: String,
    /// The choices the implementer made where the item left one open.
    pub assumptions: Vec<String>,
    /// The names of the checks that passed.
    pub checks: Vec<String>,
    /// How the pull request puts all this in order.
    #[serde(default, skip_serializing_if = "Layout::is_summary_first")]
    pub layout: Layout,
}

/// How the text of a pull request is laid out. It is written down with the publication, and the text
/// each value gives never changes: an open pull request that has any other text counts as edited by
/// a person, and is left alone from then on. A new look is a new value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Layout {
    /// The implementer's summary, its choices, the checks, then the evidence. A record that names no
    /// layout has this one.
    #[default]
    SummaryFirst,
    /// The story of the change, then everything else folded away.
    StoryFirst,
}

impl Layout {
    /// The layout for work that has this `story`. An implementer that filled the repository's
    /// template (`by_template`) has laid the text out in its summary already.
    pub const fn of(story: Option<&Story>, by_template: bool) -> Self {
        if story.is_some() && !by_template {
            Self::StoryFirst
        } else {
            Self::SummaryFirst
        }
    }

    const fn is_summary_first(&self) -> bool {
        matches!(self, Self::SummaryFirst)
    }

    /// A choice of the implementer as this layout prints it.
    fn choice(self, choice: &str, private: &[&str]) -> String {
        match self {
            Self::SummaryFirst => public_text(&plain_line(choice), private),
            Self::StoryFirst => markdown::of_plain(&public_line(choice, private)),
        }
    }
}

impl Account {
    /// The account of the work named `title`, to be laid out as `layout`. A directory in `private` is
    /// this machine's: it is cut out where the texts name a file by its full path. One right under
    /// the root stays where a character outside ASCII that is no blank stands beside it. A phrase by
    /// which a forge would close an issue is defused, also where a line break parts it, and so is a
    /// name it would notify.
    pub fn new(
        title: &str,
        summary: &str,
        assumptions: &[String],
        checks: Vec<String>,
        private: &[&str],
        layout: Layout,
    ) -> Self {
        Self {
            title: public_title(title),
            summary: public_text(summary, private),
            assumptions: assumptions
                .iter()
                .map(|assumption| layout.choice(assumption, private))
                .filter(|assumption| !assumption.is_empty())
                .collect(),
            checks,
            layout,
        }
    }

    /// The body of the pull request: this account with the `story` of the change, where the layout
    /// tells it, and the `evidence` of the run.
    pub(super) fn body(&self, story: Option<&Story>, evidence: &str) -> String {
        match (self.layout, story) {
            (Layout::StoryFirst, Some(story)) => self.story_first(story, evidence),
            (Layout::StoryFirst, None) | (Layout::SummaryFirst, _) => self.summary_first(evidence),
        }
    }

    fn summary_first(&self, evidence: &str) -> String {
        let mut text = String::new();
        if !self.summary.is_empty() {
            let _ = writeln!(text, "{}\n", self.summary);
        }
        list(&mut text, &format!("## {CHOICES}"), &self.assumptions);
        list(&mut text, "## Checked", &self.checks);
        let _ = write!(text, "---\n{evidence}");
        text
    }

    /// The summary is Markdown of the implementer's own, so it stands last: a block or a comment that
    /// it leaves open hides nothing after it.
    fn story_first(&self, story: &Story, evidence: &str) -> String {
        let plain = |lines: &[String]| -> Vec<String> {
            lines.iter().map(|line| markdown::of_plain(line)).collect()
        };
        let mut text = String::new();
        if let Some(why) = story.why() {
            let _ = writeln!(text, "## Why\n\n{}\n", markdown::of_plain(why));
        }
        list(&mut text, "## What changed", &plain(story.changes()));
        let mut checks = plain(story.checks());
        if story.more_checks() > 0 {
            checks.push(format!("and {} more", story.more_checks()));
        }
        list(&mut text, "## Checked", &checks);
        // A forge reads Markdown inside the block only after a blank line.
        let _ = writeln!(
            text,
            "<details>\n<summary>The run and the full account of the work</summary>\n\n{evidence}"
        );
        list(&mut text, &format!("### {CHOICES}"), &self.assumptions);
        if !self.summary.is_empty() {
            let _ = writeln!(text, "### Summary\n\n{}\n", self.summary);
        }
        text.push_str("</details>\n");
        text
    }
}

/// Adds `lines` under `heading` to `text`, and nothing where there are none.
fn list(text: &mut String, heading: &str, lines: &[String]) {
    if lines.is_empty() {
        return;
    }
    let _ = writeln!(text, "{heading}\n");
    for line in lines {
        let _ = writeln!(text, "- {line}");
    }
    text.push('\n');
}

/// How the change looks, as the work tells it.
#[derive(Debug, Clone, Default)]
pub struct Looks<'a> {
    /// The views that show the change, in the order of the implementer.
    pub views: Vec<SaidView<'a>>,
    /// Why there is nothing to see, which counts only without a view.
    pub no_views: &'a str,
}

/// A view as the implementer named it, with the pictures there are of it.
#[derive(Debug, Clone)]
pub struct SaidView<'a> {
    /// What it is called.
    pub name: &'a ViewName,
    /// What to look at, in the implementer's own words.
    pub caption: &'a str,
    /// How it looked before the work, when a picture shows that.
    pub before: Option<Picture>,
    /// How it looks after the work, or why no picture shows that.
    pub after: After,
}

impl SaidView<'_> {
    fn public(self, private: &[&str]) -> ShownView {
        let caption = public_line(self.caption, private);
        ShownView::new(self.name.clone(), &caption, self.before, self.after)
    }
}

/// The story of the work named `title`, as plain text that everybody may read; `None` when the
/// implementer told neither a `why` nor a change, whatever `looks` shows. Characters that a reader
/// would not see are left out first, so that they keep nothing from being found. The directories in
/// `private` are cut out and phrases that would close an issue are defused before anything is
/// shortened, so that no cut leaves a part of either. A name stands in it as it was written:
/// whoever prints the story keeps it from calling anybody.
pub fn public_story(
    title: &str,
    why: &str,
    changes: &[String],
    checks: &[String],
    looks: Looks<'_>,
    private: &[&str],
) -> Option<Story> {
    let public = |texts: &[String]| -> Vec<String> {
        texts
            .iter()
            .map(|text| public_line(text, private))
            .collect()
    };
    let story = Story::new(
        &public_line(title, private),
        &public_line(why, private),
        &public(changes),
        &public(checks),
    )?;
    let views = looks.views.into_iter().map(|view| view.public(private));
    Some(story.with_views(views.collect(), &public_line(looks.no_views, private)))
}

/// What a step that only answers says to the person who reads it: the summary of its `report`, then the
/// choices it made. Empty when the summary says nothing.
pub fn answer_of(report: &Report, private: &[&str]) -> String {
    let summary = public_answer(&report.summary, private);
    if summary.trim().is_empty() {
        return String::new();
    }
    let choices: Vec<String> = report
        .assumptions
        .iter()
        .map(|choice| public_answer(&plain_line(choice), private))
        .filter(|choice| !choice.is_empty())
        .collect();
    let mut text = format!("{summary}\n\n");
    list(&mut text, &format!("## {CHOICES}"), &choices);
    text.trim_end().to_owned()
}

/// The longest first line of a commit made for an item, in characters.
const LONGEST_SUBJECT: usize = 72;

/// The line that names the work: what the implementer calls the change, or the item's title when it
/// gave no line that everybody may read. One that names a directory in `private` where
/// [`Account::new`] would cut it out is not such a line, nor is one with a word that begins as a path
/// from the root of a machine or from a home.
pub fn work_title<'a>(said: &'a str, item: &'a str, private: &[&str]) -> &'a str {
    let line = plain_line(said);
    let names_a_place = without_directories(&line, private) != line
        || line.split(' ').any(|word| {
            word.trim_start_matches(['`', '"', '\'', '('])
                .starts_with(['/', '~'])
        });
    if names_a_place || public_title(said).is_none() {
        item
    } else {
        said
    }
}

/// The first line of the commit of work on `item`: `title`, cut at a word, where the repository
/// lets its commits say so and the title can stand there.
pub fn work_subject(item: ItemId, title: Option<&str>) -> String {
    title.and_then(public_title).map_or_else(
        || format!("Work item {item}"),
        |title| cut_at_word(&title, LONGEST_SUBJECT),
    )
}

#[cfg(test)]
#[path = "account_tests.rs"]
mod tests;
