//! What lists, shows and files items, as clap reads it.

use clap::{Args, Subcommand, ValueEnum};

use yw_domain::handle::Handle;
use yw_domain::item::{
    ExternalRef, ItemKey, ItemStatus, Priority, Severity, SimilarAnswer, Stage, Title,
};
use yw_domain::label::LabelName;

use super::changes::{OrNone, parse_priority};

/// A state of a work item.
#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum StatusArg {
    /// Nobody holds it.
    Open,
    /// A member holds it.
    Claimed,
    /// Completed.
    Done,
    /// Given up.
    Dropped,
}

impl From<StatusArg> for ItemStatus {
    fn from(value: StatusArg) -> Self {
        match value {
            StatusArg::Open => Self::Open,
            StatusArg::Claimed => Self::Claimed,
            StatusArg::Done => Self::Done,
            StatusArg::Dropped => Self::Dropped,
        }
    }
}

/// `yw items`.
#[derive(Debug, Args)]
pub struct ItemsArgs {
    /// Only the items you hold.
    #[arg(long, conflicts_with = "holder")]
    pub mine: bool,
    /// Only the items this member holds.
    #[arg(long, value_parser = Handle::parse)]
    pub holder: Option<Handle>,
    /// Only the items in this state.
    #[arg(long, value_enum)]
    pub status: Option<StatusArg>,
    /// Only the items at one of these stages, comma-separated: `open`, `claimed`, `in_review`,
    /// `ready_for_qa`, `closed`.
    #[arg(long, value_parser = Stage::parse, value_delimiter = ',')]
    pub stage: Vec<Stage>,
    /// Only the items whose issue is published in the project's tracker.
    #[arg(long, conflicts_with = "unpublished")]
    pub published: bool,
    /// Only the items not published in the project's tracker.
    #[arg(long)]
    pub unpublished: bool,
    /// Only the items that are part of this one.
    #[arg(long, value_parser = ItemKey::parse)]
    pub parent: Option<ItemKey>,
    /// Only the items with one of these labels, comma-separated or given again; `none` for the
    /// items with no label.
    #[arg(long = "label", value_name = "LABEL", value_parser = parse_label, value_delimiter = ',')]
    pub labels: Vec<OrNone<LabelName>>,
    /// Every item of the project, the closed ones too, in place of a page of them. Needs `--csv`.
    #[arg(
        long,
        requires = "csv",
        conflicts_with_all = [
            "mine", "holder", "status", "stage", "published", "unpublished", "parent", "labels",
            "limit", "cursor",
        ]
    )]
    pub all: bool,
    /// Print them as a table in CSV, a row for each. Needs `--all`.
    #[arg(long, requires = "all")]
    pub csv: bool,
    /// The page.
    #[command(flatten)]
    pub page: PageArgs,
}

/// Which page of a list to show.
#[derive(Debug, Args)]
pub struct PageArgs {
    /// How many entries the page holds, 1 to 100; 20 unless given.
    #[arg(long)]
    pub limit: Option<usize>,
    /// Where the page starts: the cursor the page before printed.
    #[arg(long)]
    pub cursor: Option<String>,
}

/// `yw history`.
#[derive(Debug, Args)]
pub struct HistoryArgs {
    /// The item: its local id or its reference.
    #[arg(value_parser = ItemKey::parse)]
    pub key: ItemKey,
    /// The page.
    #[command(flatten)]
    pub page: PageArgs,
}

/// A label, or `none` for no label.
fn parse_label(text: &str) -> Result<OrNone<LabelName>, String> {
    LabelName::parse_choice(text)
        .map(OrNone)
        .map_err(|error| error.to_string())
}

/// `yw new`.
#[derive(Debug, Args)]
pub struct NewArgs {
    /// The title; with `--title`, the reference in the outside tracker, `scheme:value`
    /// (`gh:acme/api#42`).
    pub first: String,
    /// The title, when the first argument is the reference.
    #[arg(long, value_parser = Title::parse)]
    pub title: Option<Title>,
    /// The reference in the outside tracker, `scheme:value`; an item without one is local.
    #[arg(long = "ref", value_parser = ExternalRef::parse, conflicts_with = "title")]
    pub reference: Option<ExternalRef>,
    /// What the item is about, in a few sentences.
    #[arg(long)]
    pub summary: Option<String>,
    /// The severity, S1 to S4.
    #[arg(long, value_parser = Severity::parse)]
    pub severity: Option<Severity>,
    /// The module, one the project's settings list.
    #[arg(long)]
    pub module: Option<String>,
    /// The environment, one the project's settings list.
    #[arg(long)]
    pub environment: Option<String>,
    /// The work type, one the project's settings list.
    #[arg(long)]
    pub work_type: Option<String>,
    /// The priority: 0 to 4, lower is sooner.
    #[arg(long, value_parser = parse_priority)]
    pub priority: Option<Priority>,
    /// The repository it belongs to, one the project lists: its id (`api`) or its remote's path
    /// (`acme/api`).
    #[arg(long)]
    pub repo: Option<String>,
    /// The item it is part of.
    #[arg(long, value_parser = ItemKey::parse)]
    pub parent: Option<ItemKey>,
    /// A label of the project it has from the start; give it again for another.
    #[arg(long = "label", value_name = "LABEL", value_parser = LabelName::parse, value_delimiter = ',')]
    pub labels: Vec<LabelName>,
    /// Publish it in the tracker at once.
    #[arg(long)]
    pub publish: bool,
    /// An open item that is the same work: nothing is created, and that item is shown.
    #[arg(long, value_parser = ItemKey::parse)]
    pub same: Vec<ItemKey>,
    /// An open item this work follows from.
    #[arg(long, value_parser = ItemKey::parse)]
    pub follow_up: Vec<ItemKey>,
    /// An open item this work is related to.
    #[arg(long, value_parser = ItemKey::parse)]
    pub sibling: Vec<ItemKey>,
    /// An open item that is the same work in another repository.
    #[arg(long, value_parser = ItemKey::parse)]
    pub twin: Vec<ItemKey>,
    /// An open item that looks alike and is other work; yw does not ask about it again.
    #[arg(long, value_parser = ItemKey::parse)]
    pub differs: Vec<ItemKey>,
}

impl NewArgs {
    /// The reference and the title: the first argument is the reference when `--title` is
    /// given, and the title otherwise.
    ///
    /// # Errors
    /// The sentence saying which argument is not valid.
    pub fn named(&self) -> Result<(Option<ExternalRef>, Title), String> {
        match &self.title {
            Some(title) => {
                let reference = ExternalRef::parse(&self.first).map_err(|error| {
                    format!("with --title, the first argument is the reference: {error}")
                })?;
                Ok((Some(reference), title.clone()))
            }
            None => {
                let title = Title::parse(&self.first)
                    .map_err(|error| format!("the title is not valid: {error}"))?;
                Ok((self.reference.clone(), title))
            }
        }
    }

    /// Every answer given, each with the open item it is about.
    pub fn answers(&self) -> Vec<(SimilarAnswer, &ItemKey)> {
        [
            (SimilarAnswer::Same, &self.same),
            (SimilarAnswer::FollowUp, &self.follow_up),
            (SimilarAnswer::Sibling, &self.sibling),
            (SimilarAnswer::Twin, &self.twin),
            (SimilarAnswer::Differs, &self.differs),
        ]
        .into_iter()
        .flat_map(|(answer, keys)| keys.iter().map(move |key| (answer, key)))
        .collect()
    }
}

/// `yw search`.
#[derive(Debug, Args)]
pub struct SearchArgs {
    /// The words to look for.
    pub phrase: String,
    /// How many items to show, 1 to 10.
    #[arg(long, value_parser = clap::value_parser!(u8).range(1..=10))]
    pub limit: Option<u8>,
}

/// A work item named by its local id or its reference.
#[derive(Debug, Args)]
pub struct KeyArgs {
    /// The item: its local id (`12`) or its reference (`gh:acme/api#42`).
    #[arg(value_parser = ItemKey::parse)]
    pub key: ItemKey,
}

/// `yw dep`.
#[derive(Debug, Subcommand)]
pub enum DepCommand {
    /// Record that the item is blocked by another; an import never removes this edge.
    Add(DepArgs),
    /// Remove that the item is blocked by another.
    Rm(DepArgs),
}

/// `yw dep add` and `yw dep rm`.
#[derive(Debug, Args)]
pub struct DepArgs {
    /// The item that waits: its local id or its reference.
    #[arg(value_parser = ItemKey::parse)]
    pub key: ItemKey,
    /// The item it waits for: its local id or its reference.
    #[arg(long = "blocked-by", value_parser = ItemKey::parse)]
    pub blocked_by: ItemKey,
}
