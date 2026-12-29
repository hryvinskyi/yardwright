//! Claims, the edits they allow and the grants beside them, as clap reads them.

use std::path::PathBuf;

use clap::{ArgGroup, Args, Subcommand};

use yw_domain::handle::Handle;
use yw_domain::ids::GrantId;
use yw_domain::item::ItemKey;
use yw_domain::radar::BranchName;
use yw_domain::review::PrRef;

use crate::commands::work::branch::NamedBranch;

/// `yw claim`.
#[derive(Debug, Args)]
#[command(args_conflicts_with_subcommands = true, subcommand_negates_reqs = true)]
pub struct ClaimArgs {
    /// What to do with a claim you hold, in place of claiming.
    #[command(subcommand)]
    pub action: Option<ClaimAction>,
    /// The item: its local id or its reference.
    #[arg(value_parser = ItemKey::parse, required = true)]
    pub key: Option<ItemKey>,
    /// An area you will change: `repo:area`, or a name one repository declares. Repeat it for
    /// several.
    #[arg(long = "area")]
    pub areas: Vec<String>,
    /// Make the claim wide over these areas, comma-separated, for a change that cuts across them:
    /// it holds none of them, and each member holding one is asked to acknowledge, which lets you
    /// edit there. Needs `--reason`.
    #[arg(long = "wide", value_delimiter = ',', requires = "reason")]
    pub wide: Vec<String>,
    /// Why the wide change is made, as the members it asks read it.
    #[arg(long, requires = "wide")]
    pub reason: Option<String>,
    /// The work is debt only — refactoring, clean-up — not a feature: a feature claim that needs
    /// one of its areas takes it, after you hand it over. Applies to a new claim; a renewal keeps
    /// the kind the claim has.
    #[arg(long)]
    pub debt: bool,
    /// The branch your work is on, `[<repo>:]<branch>`: the repository by its id or its remote's
    /// path, this checkout's repository when left out. It is what the overlap radar measures for
    /// the claim, until a pull request's head or the branch of a worktree held for the item
    /// replaces it. Repeat it for a branch in each of several repositories.
    #[arg(long = "branch", value_parser = NamedBranch::parse)]
    pub branches: Vec<NamedBranch>,
}

/// What `yw claim` does with a claim the member holds.
#[derive(Debug, Subcommand)]
pub enum ClaimAction {
    /// Record a pull request of your claim: the claim waits in review and never goes stale while
    /// the pull request is open. It keeps its areas, so nobody edits the files under review, unless
    /// its tracker moves the item into a state the project hands work on at, or an area your work
    /// has not touched for the project's idle period is given back. Its merge completes the claim,
    /// unless `--more` says more pull requests of the item follow. Record a pull request that
    /// delivers several items on each of them, one call for each: its merge completes only the
    /// items it is recorded on.
    Review(ReviewArgs),
    /// Give areas of your claim up. An area another member's feature claim waits for moves to it
    /// at once: commit and push what you have there first, and list the files you hand over in
    /// the conversation that asked for it.
    Narrow(NarrowArgs),
}

/// `yw claim narrow`.
#[derive(Debug, Args)]
pub struct NarrowArgs {
    /// The item: its local id or its reference.
    #[arg(value_parser = ItemKey::parse)]
    pub key: ItemKey,
    /// An area to give up: `repo:area`, or a name one repository declares. Repeat it for several.
    #[arg(long = "area", required = true)]
    pub areas: Vec<String>,
}

/// `yw claim review`.
#[derive(Debug, Args)]
#[command(group(ArgGroup::new("which").required(true).args(["pr", "drop_pr"])))]
pub struct ReviewArgs {
    /// The item: its local id or its reference.
    #[arg(value_parser = ItemKey::parse)]
    pub key: ItemKey,
    /// The pull request to record, `<owner>/<repo>#<number>`.
    #[arg(long, value_parser = PrRef::parse)]
    pub pr: Option<PrRef>,
    /// More pull requests of the item follow this one: its merge returns the claim to work
    /// rather than completing it.
    #[arg(long, requires = "pr")]
    pub more: bool,
    /// The pull request's head branch (`bob/42-refunds` or `refs/heads/bob/42-refunds`): the
    /// claim's branch in the pull request's repository from then on. Without it, the claim takes the
    /// head another claim of yours learned from the pull request, or else the one yw read from the
    /// tracker while the pull request is open, if any.
    #[arg(long, requires = "pr", value_parser = BranchName::parse_ref)]
    pub head: Option<BranchName>,
    /// Remove a pull request you recorded by mistake; with none left, the claim is worked on
    /// again. Your other claims that record it keep it.
    #[arg(long, value_parser = PrRef::parse, conflicts_with = "pr")]
    pub drop_pr: Option<PrRef>,
}

/// `yw takeover`.
#[derive(Debug, Args)]
pub struct TakeoverArgs {
    /// The item: its local id or its reference.
    #[arg(value_parser = ItemKey::parse)]
    pub key: ItemKey,
    /// Why, sent to the member who held it. Leave it out, with a yw server from 0.1.11 on, and
    /// yw tells them how long their claim showed no sign of work.
    #[arg(long)]
    pub reason: Option<String>,
    /// An area you will change. Repeat it for several.
    #[arg(long = "area")]
    pub areas: Vec<String>,
    /// Make the new claim debt work; without it, the claim keeps the kind the stale one had.
    #[arg(long)]
    pub debt: bool,
    /// Make the new claim a feature; without it, the claim keeps the kind the stale one had.
    #[arg(long, conflicts_with = "debt")]
    pub feature: bool,
}

/// `yw check`.
#[derive(Debug, Args)]
#[command(group(ArgGroup::new("what").required(true).args(["paths", "git_range", "push"])))]
pub struct CheckArgs {
    /// The paths you are about to change, relative to the current directory or absolute.
    pub paths: Vec<PathBuf>,
    /// Warn about every path the commits of this range change (`origin/main..HEAD`), merge
    /// commits left out. Warnings only: the command always succeeds.
    #[arg(long, value_name = "REV-RANGE", conflicts_with = "paths")]
    pub git_range: Option<String>,
    /// With `--git-range`, only the commits of this author; `me` is the author git is set up as.
    #[arg(long, requires = "git_range", conflicts_with = "paths")]
    pub author: Option<String>,
    /// Check the push git describes on standard input, as its pre-push hook receives it
    /// (`<local ref> <local sha> <remote ref> <remote sha>` per line), with the hook's arguments
    /// as `--remote "$1" --url "$2"`: refused for a protected branch of the repository pushed to
    /// that you are not among the pushers of — judged from what this machine remembers, even when
    /// the server cannot be reached — and while a slot another member holds freezes a ref it
    /// pushes to; silent otherwise. Anything else that keeps it from deciding lets the push go
    /// with one warning.
    #[arg(long, conflicts_with_all = ["paths", "git_range"])]
    pub push: bool,
    /// With `--push`, the remote pushed to: its name, or the URL when the push named none (the
    /// pre-push hook's first argument). Without it, the push is judged as one to the repository
    /// the checkout governs.
    #[arg(long, requires = "push")]
    pub remote: Option<String>,
    /// With `--push`, the URL pushed to (the pre-push hook's second argument).
    #[arg(long, requires = "push")]
    pub url: Option<String>,
}

/// `yw grant`.
#[derive(Debug, Args)]
pub struct GrantArgs {
    /// The grantee's work item: its local id or its reference.
    #[arg(value_parser = ItemKey::parse)]
    pub key: ItemKey,
    /// The area you hold.
    #[arg(long)]
    pub area: String,
    /// The member who may edit in it.
    #[arg(long, value_parser = Handle::parse)]
    pub to: Handle,
}

/// `yw ask-grant`.
#[derive(Debug, Args)]
pub struct AskGrantArgs {
    /// Your work item, the one that needs the edit: its local id or its reference.
    #[arg(value_parser = ItemKey::parse)]
    pub key: ItemKey,
    /// The area you need to edit in.
    #[arg(long)]
    pub area: String,
}

/// `yw revoke-grant`.
#[derive(Debug, Args)]
pub struct RevokeGrantArgs {
    /// The grant's id.
    #[arg(value_parser = parse_grant)]
    pub id: GrantId,
}

fn parse_grant(text: &str) -> Result<GrantId, String> {
    text.parse::<u64>()
        .ok()
        .filter(|number| *number > 0)
        .map(GrantId)
        .ok_or_else(|| format!("'{text}' is not a grant id; ids are whole numbers"))
}
