//! The arguments of `yw candidate`.

use std::num::ParseIntError;
use std::path::{Path, PathBuf};

use clap::{Args, Subcommand};

use yw_candidate::ChangeName;
use yw_domain::ids::ProposalId;
use yw_domain::proposal::{CandidateStart, ProposalWords};

/// `yw candidate`.
#[derive(Debug, Subcommand)]
pub enum CandidateCommand {
    /// Show which changes go out together, in which order they are joined, and what would check them.
    /// Joins and checks nothing.
    Show(ComposeArgs),
    /// Join the changes and check what they make together, in a tree of its own. When that fails, look
    /// for the fewest of them that cause it. Exits 0 when the candidate passed, 1 when it did not, and
    /// 3 when what its checks need was not there.
    Check(CheckCandidateArgs),
    /// List the candidates of this repository that were checked on this machine.
    List,
    /// Show once more what came of checking a candidate.
    Report(CandidateReportArgs),
    /// Tell the work items of the changes that break a candidate about it, with one note on each. The note
    /// holds the commits, whether each change is needed for the failure, and the commands of
    /// `.git/yw/release.toml` that show it, but nothing of what they printed.
    Tell(WorkOnCandidateArgs),
    /// Delete what is kept here of a candidate: its record, what the commands printed, and the refs that
    /// hold its commits. The branches of the changes stay as they are.
    Remove(WorkOnCandidateArgs),
    /// Propose a candidate that passed here to those who may approve it. They are told of it, and see its
    /// changes, how it is published and the way back. Nothing is published.
    Propose(WorkOnCandidateArgs),
    /// List the candidates of the project that wait to be approved or published.
    Proposals(ProposalsArgs),
    /// Show a proposed candidate: its changes, who decided what, how it is published and the way back.
    Proposal(ProposedCandidateArgs),
    /// Approve a proposed candidate, so that it can be published. Shows all of it and asks first. This is a
    /// decision of a person: an agent gives the command only when its person said so of this candidate.
    Approve(ApproveArgs),
    /// Decline a proposed candidate. It can be proposed again, and then it needs a new approval.
    Decline(DeclineArgs),
    /// Take back a proposed candidate, also one that is approved. Once its publication began, whoever may
    /// approve it can give it up in this way, when nobody can find out how it ended.
    Withdraw(WithdrawArgs),
    /// Publish an approved candidate that passed on this machine, by the program that the project names, and
    /// wait until its version works. A publication that was broken off is gone on with: the program is
    /// asked what became of it before anything else. Exits 0 when the version works, 1 when the candidate
    /// may not go out or did not, and 3 when that is not known yet: give the command again then.
    Publish(PublishCandidateArgs),
}

/// A candidate that was proposed.
#[derive(Debug, Args)]
pub struct ProposedCandidateArgs {
    /// The beginning of its name, as `yw candidate proposals` shows it.
    #[arg(value_parser = CandidateStart::parse)]
    pub id: CandidateStart,
}

/// `yw candidate proposals`.
#[derive(Debug, Args)]
pub struct ProposalsArgs {
    /// Also list those that were declined, taken back or published, or whose publication failed.
    #[arg(long)]
    pub all: bool,
}

/// `yw candidate approve`.
#[derive(Debug, Args)]
pub struct ApproveArgs {
    /// Which candidate it is.
    #[command(flatten)]
    pub candidate: ProposedCandidateArgs,
    /// Do not ask: the person has seen this candidate and approves it.
    #[arg(long)]
    pub yes: bool,
}

/// `yw candidate decline`.
#[derive(Debug, Args)]
pub struct DeclineArgs {
    /// Which candidate it is.
    #[command(flatten)]
    pub candidate: ProposedCandidateArgs,
    /// Why, in up to 2000 characters. Whoever proposed it reads this.
    #[arg(value_parser = ProposalWords::parse)]
    pub why: ProposalWords,
}

/// `yw candidate withdraw`.
#[derive(Debug, Args)]
pub struct WithdrawArgs {
    /// Which candidate it is.
    #[command(flatten)]
    pub candidate: ProposedCandidateArgs,
    /// Why, in up to 2000 characters. Once the publication began, say what is known of it.
    #[arg(value_parser = ProposalWords::parse)]
    pub why: Option<ProposalWords>,
    /// Do not ask when the publication began: the person gives it up.
    #[arg(long)]
    pub yes: bool,
}

/// `yw candidate publish`.
#[derive(Debug, Args)]
pub struct PublishCandidateArgs {
    /// Which candidate it is.
    #[command(flatten)]
    pub candidate: ProposedCandidateArgs,
    /// Publish only this proposal of the candidate, by its number. Refused when the candidate has another
    /// one by now. The number stands at the end of the key that `yw candidate proposal` shows.
    #[arg(long, value_name = "NUMBER", value_parser = proposal_number)]
    pub proposal: Option<ProposalId>,
    /// Where it was asked for.
    #[command(flatten)]
    pub from: AskedArgs,
}

/// A candidate that was checked on this machine.
#[derive(Debug, Args)]
pub struct OneCandidateArgs {
    /// The beginning of its name, as `yw candidate list` shows it.
    pub id: String,
}

/// Something that is done with a candidate which was checked on this machine.
#[derive(Debug, Args)]
pub struct WorkOnCandidateArgs {
    /// Which candidate it is.
    #[command(flatten)]
    pub candidate: OneCandidateArgs,
    /// Where it was asked for.
    #[command(flatten)]
    pub from: AskedArgs,
}

impl WorkOnCandidateArgs {
    /// The directory of what was asked for in the browser, when it was.
    pub fn asked(&self) -> Option<&Path> {
        self.from.asked.as_deref()
    }
}

/// How a listener has this process carry out what was asked for in the browser.
#[derive(Debug, Args)]
pub struct AskedArgs {
    /// The directory of that, which this process holds and says its end in.
    #[arg(long, hide = true, value_name = "DIRECTORY")]
    pub asked: Option<PathBuf>,
}

/// `yw candidate check`.
#[derive(Debug, Args)]
pub struct CheckCandidateArgs {
    /// Which changes are checked.
    #[command(flatten)]
    pub compose: ComposeArgs,
    /// Go on with a check of the same changes that was broken off or ran out of trials or time. What was
    /// tried is not tried again.
    #[arg(long = "continue")]
    pub go_on: bool,
    /// Where it was asked for.
    #[command(flatten)]
    pub from: AskedArgs,
}

/// `yw candidate report`.
#[derive(Debug, Args)]
pub struct CandidateReportArgs {
    /// Which candidate it was.
    #[command(flatten)]
    pub candidate: OneCandidateArgs,
    /// Print its changes alone, as a list in Markdown for the description of a release: the title and the
    /// work item of each.
    #[arg(long)]
    pub notes: bool,
}

/// Which changes make a candidate.
#[derive(Debug, Args)]
pub struct ComposeArgs {
    /// The name of the candidate in `.git/yw/release.toml`.
    pub name: String,
    /// Join this change: a branch, a tag or a commit. Repeat it for each. The command of the file that
    /// lists the changes is not asked then.
    #[arg(long = "change", value_name = "CHANGE", value_parser = change_name)]
    pub changes: Vec<ChangeName>,
    /// Leave this change of the list out. Repeat it for each.
    #[arg(long, value_name = "CHANGE", value_parser = change_name)]
    pub without: Vec<ChangeName>,
}

fn change_name(text: &str) -> Result<ChangeName, String> {
    ChangeName::parse(text).map_err(|why| why.to_string())
}

fn proposal_number(text: &str) -> Result<ProposalId, ParseIntError> {
    text.parse().map(ProposalId)
}
