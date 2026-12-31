//! Publishing a commit of the checkout for the team.
//!
//! What stands in the way is found before the commit is read, and the server compares again: it moves a
//! branch only from where this command saw it.

mod sending;

use std::collections::HashMap;

use serde::Serialize;
use yw_code_graph::{Graph, History, Order, View};
use yw_code_model::publication::{Pointer, Requirements, Target};
use yw_code_model::snapshot::Revision;
use yw_domain::radar::BranchName;
use yw_domain::repo::RepoId;
use yw_secret::model::shown;

use self::sending::{Sender, Sent, Step};
use super::consent::{Replacing, agreed};
use super::order::{Line, Replace, Ruling, rule};
use super::remote::stands_at;
use super::{Ours, Team, pointer};
use crate::cli::PublishCode;
use crate::commands::code::{covered, failure, required, telling};
use crate::commands::secret_input::StandardInput;
use crate::commands::work::quoted;
use crate::failure::Failure;
use crate::output::Printer;

/// What became of a commit that was to be published.
#[derive(Debug, Serialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum Publishing {
    /// It is what the branch names now.
    Published {
        #[serde(flatten)]
        went: Box<Went>,
        /// The commit at which the branch left the default one, where the server did not have it.
        #[serde(skip_serializing_if = "Option::is_none")]
        base: Option<Box<Went>>,
    },
    /// Nothing was published: the commit that is published comes after it.
    Older {
        repository: RepoId,
        target: Target,
        revision: Revision,
        /// Where the branch stands.
        published: Pointer,
    },
}

/// A snapshot that its target names now.
#[derive(Debug, Serialize)]
pub struct Went {
    pub repository: RepoId,
    pub target: Target,
    pub revision: Revision,
    pub generation: u64,
    pub pointer: Pointer,
    /// Whether the same snapshot was published there before.
    pub was_there: bool,
    /// The commit that the target was at before.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub replaced: Option<Revision>,
    /// Whether it does not come after that commit.
    pub out_of_order: bool,
    pub sent: Sent,
}

/// How far one attempt came.
enum Attempt<T> {
    Done(T),
    /// Somebody else published the target since the catalogue was read.
    Moved,
}

/// The commit that a person or a job asked to publish.
struct Job<'a> {
    team: &'a Team,
    graph: &'a Graph,
    env: &'a HashMap<String, String>,
    printer: Printer,
    branch: BranchName,
    revision: Revision,
    line: Line,
    requirements: Requirements,
    texts: bool,
}

/// Publishes a commit of the checkout.
///
/// # Errors
/// A [`Failure`] that names what is in the way. Nothing is published then.
pub fn publish(
    args: PublishCode,
    graph: &Graph,
    env: &HashMap<String, String>,
    printer: Printer,
) -> Result<(), Failure> {
    let team = Team::connect(env, printer)?;
    let ours = team.ours()?;
    if args.texts && !ours.entry.texts {
        return Err(Failure::refused(
            "texts_off",
            format!(
                "The settings keep no texts of {}. Publish without --texts, or ask an admin to turn them on.",
                ours.entry.repository
            ),
        ));
    }
    let history = graph.history();
    let (branch, revision) = chosen(&args, &ours.default, history)?;
    let line = if branch == ours.default {
        Line::Default
    } else if history
        .is_tip(branch.as_str(), &revision)
        .map_err(failure)?
    {
        Line::Tip
    } else {
        Line::Passed
    };
    let mut replace = match args.replace {
        None => Replace::No,
        Some(None) => Replace::Ask,
        Some(Some(named)) => Replace::Named(named),
    };
    let job = Job {
        team: &team,
        graph,
        env,
        printer,
        branch,
        revision,
        line,
        requirements: required(args.require),
        texts: args.texts,
    };
    let done = match job.attempt(&ours, &mut replace)? {
        Attempt::Done(done) => done,
        Attempt::Moved => {
            printer.note(
                "The branch was published again meanwhile, so the commits are compared once more.",
            );
            match job.attempt(&team.ours()?, &mut replace)? {
                Attempt::Done(done) => done,
                Attempt::Moved => {
                    return Err(Failure::refused(
                        "target_moved",
                        format!(
                            "{} was published again while this commit was sent, and nothing was replaced. Run the command again.",
                            shown(job.branch.as_str())
                        ),
                    ));
                }
            }
        }
    };
    printer.show_foreign(&done, || telling::publishing(&done));
    Ok(())
}

/// The branch and the commit that are meant. Only a commit of the default branch is taken for that branch
/// by itself: whoever means another one says so.
fn chosen(
    args: &PublishCode,
    default: &BranchName,
    history: History<'_>,
) -> Result<(BranchName, Revision), Failure> {
    let revision = history.revision(args.rev.as_deref().unwrap_or("HEAD"));
    let revision = revision.map_err(failure)?;
    if let Some(target) = &args.target {
        return Ok((target.clone(), revision));
    }
    if is_on(default, &revision, history)? {
        return Ok((default.clone(), revision));
    }
    let here = history
        .branch()
        .filter(|here| args.rev.is_none() && here != default.as_str());
    let own = here.map_or_else(|| "<its branch>".to_owned(), |here| quoted(&here));
    let default = shown(default.as_str());
    Err(Failure::config(
        "other_branch",
        format!(
            "Nothing was published: {revision} is not on {default}, as far as this clone knows. Pass --target {own} to publish it as its own branch, or --target {default} if it is to be published as that one."
        ),
    ))
}

/// Whether a branch has a commit, as far as this clone knows.
fn is_on(branch: &BranchName, one: &Revision, history: History<'_>) -> Result<bool, Failure> {
    for tip in history.tips(branch.as_str()).map_err(failure)? {
        match history.order(one, &tip).map_err(failure)? {
            Order::Same | Order::After => return Ok(true),
            Order::Before | Order::Apart | Order::Unknown => {}
        }
    }
    Ok(false)
}

impl Job<'_> {
    /// Publishes the commit where the branch stands as the catalogue says.
    fn attempt(&self, ours: &Ours, replace: &mut Replace) -> Result<Attempt<Publishing>, Failure> {
        let target = Target::Branch(self.branch.to_string());
        let mut out_of_order = false;
        if let Some(now) = pointer(&ours.entry, &target) {
            let order = self.graph.history().order(&now.revision, &self.revision);
            let order = order.map_err(failure)?;
            let published = Some((&now.revision, order));
            let mut ruling = rule(published, self.line, replace);
            if ruling == Ruling::Unknown && self.is_confirmed() {
                ruling = rule(published, Line::Confirmed, replace);
            }
            if ruling == Ruling::Ask {
                self.ask(now, order)?;
                *replace = Replace::Named(now.revision.clone());
                ruling = rule(published, self.line, replace);
            }
            match ruling {
                Ruling::Publish {
                    out_of_order: is_so,
                } => out_of_order = is_so,
                Ruling::Older => {
                    return Ok(Attempt::Done(Publishing::Older {
                        repository: ours.entry.repository.clone(),
                        target,
                        revision: self.revision.clone(),
                        published: now.clone(),
                    }));
                }
                Ruling::Ask | Ruling::Apart | Ruling::Unknown | Ruling::Other => {
                    return Err(self.refused(ruling, now));
                }
            }
        }
        self.read(&self.revision, &self.requirements)?;
        let base = match self.line {
            Line::Default => None,
            Line::Tip | Line::Confirmed | Line::Passed => self.base(ours)?,
        };
        let went = match &base {
            Some(base) => match self.provide(base)? {
                Attempt::Done(went) => went,
                Attempt::Moved => return Ok(Attempt::Moved),
            },
            None => None,
        };
        let step = Step {
            target,
            revision: &self.revision,
            base: base.as_ref(),
            out_of_order,
            requirements: self.requirements.clone(),
        };
        Ok(match self.sender().carry_out(ours, step)? {
            Attempt::Done(done) => Attempt::Done(Publishing::Published {
                went: Box::new(done),
                base: went.map(Box::new),
            }),
            Attempt::Moved => Attempt::Moved,
        })
    }

    /// Whether the remote says that the branch stands at the commit at this moment. It is asked only about
    /// a branch that stands there as far as this clone knows. After a force push a new clone never has the
    /// commit that was published before, so nothing here can say which of the two is newer.
    fn is_confirmed(&self) -> bool {
        match self.line {
            Line::Default | Line::Passed => false,
            Line::Confirmed => true,
            Line::Tip => {
                let asked = stands_at(self.graph.root(), &self.branch, self.env);
                self.team.answer(asked).as_ref() == Some(&self.revision)
            }
        }
    }

    /// Asks a person whether the published commit is to be replaced.
    fn ask(&self, now: &Pointer, order: Order) -> Result<(), Failure> {
        let replacing = Replacing {
            branch: &self.branch,
            published: &now.revision,
            revision: &self.revision,
            order,
        };
        let mut input = StandardInput::new(&|name| self.env.get(name).cloned());
        agreed(&replacing, &mut input, &mut |line| self.printer.note(line))
    }

    /// Why a commit is not published in the place of another one.
    fn refused(&self, ruling: Ruling, now: &Pointer) -> Failure {
        let (published, revision) = (&now.revision, &self.revision);
        let branch = shown(self.branch.as_str());
        let is = format!("{branch} is published at {published}, and nothing was replaced");
        match ruling {
            Ruling::Apart => Failure::refused(
                "went_apart",
                format!(
                    "{is}: {revision} went apart from that commit. If it is to take its place, pass --replace {published}."
                ),
            ),
            Ruling::Unknown => Failure::refused(
                "unknown_order",
                format!(
                    "{is}: this clone does not have the whole history between that commit and {revision}, and does not know which is newer. Fetch it with git fetch --unshallow or git fetch origin {published}. If the branch was rewritten and {revision} is to take its place, pass --replace {published}."
                ),
            ),
            Ruling::Other | Ruling::Ask | Ruling::Older | Ruling::Publish { .. } => {
                Failure::refused(
                    "other_published",
                    format!(
                        "{is}: --replace names another commit. Compare {revision} with the published one, and name that one if it is to be replaced."
                    ),
                )
            }
        }
    }

    /// Brings the kept view of a commit up to date, and holds it against what has to be covered.
    fn read(&self, revision: &Revision, required: &Requirements) -> Result<(), Failure> {
        let view = View::Revision(revision.to_string());
        let done = self.graph.synchronise_requiring(&view, required);
        covered(&done.map_err(failure)?)
    }

    /// Where the commit left the default branch; none when the two have nothing in common.
    fn base(&self, ours: &Ours) -> Result<Option<Revision>, Failure> {
        let (history, default) = (self.graph.history(), &ours.default);
        let mut line = history.tips(default.as_str()).map_err(failure)?;
        let target = Target::Branch(default.to_string());
        if let Some(now) = pointer(&ours.entry, &target)
            && history.holds(&now.revision).map_err(failure)?
        {
            line.push(now.revision.clone());
        }
        let (branch, trunk) = (shown(self.branch.as_str()), shown(default.as_str()));
        if line.is_empty() {
            return Err(Failure::refused(
                "no_default_branch",
                format!(
                    "This clone does not have {trunk}, so it is not known where {branch} left it. Fetch it with git fetch origin {trunk}:refs/remotes/origin/{trunk}."
                ),
            ));
        }
        let base = history.left_at(&self.revision, &line).map_err(failure)?;
        if base.is_none() && history.is_shallow().map_err(failure)? {
            return Err(Failure::refused(
                "no_history",
                format!(
                    "The history of this clone was cut off before the commit at which {branch} left {trunk}. Fetch it with git fetch --unshallow."
                ),
            ));
        }
        Ok(base)
    }

    /// Publishes the commit at which the branch left the default one, unless the server has it. Gives what
    /// went.
    ///
    /// The catalogue is read for it once more. Reading a commit can take minutes, and the server may have
    /// deleted the base since the command began. It holds the base as soon as the publication of the branch
    /// has begun, so that only the short time until then is left in which it could go. The branch itself is
    /// published where the first catalogue had it, for that is what was compared.
    fn provide(&self, base: &Revision) -> Result<Attempt<Option<Went>>, Failure> {
        let now = self.team.ours()?;
        if self.has(&now, base) {
            return Ok(Attempt::Done(None));
        }
        Ok(match self.publish_base(&now, base)? {
            Attempt::Done(went) => Attempt::Done(Some(went)),
            Attempt::Moved => Attempt::Moved,
        })
    }

    /// Whether the server finds a snapshot of the commit at which the branch left the default one, for all
    /// that the catalogue tells.
    fn has(&self, ours: &Ours, base: &Revision) -> bool {
        let places = [
            Target::Branch(ours.default.to_string()),
            Target::Branch(self.branch.to_string()),
            Target::BaseOf(self.branch.to_string()),
        ];
        let mut targets = places.iter().filter_map(|target| ours.entry.target(target));
        targets.any(|target| {
            let mut kept = target.generations.iter();
            target.pointer.revision == *base || kept.any(|one| one.revision == *base)
        })
    }

    fn publish_base(&self, ours: &Ours, base: &Revision) -> Result<Attempt<Went>, Failure> {
        let target = Target::BaseOf(self.branch.to_string());
        let before = pointer(&ours.entry, &target);
        let before = before.map(|now| self.graph.history().order(&now.revision, base));
        // A branch that was put on another base leaves the old one, whichever is newer.
        let out_of_order = match before.transpose().map_err(failure)? {
            None | Some(Order::Same | Order::After) => false,
            Some(Order::Before | Order::Apart | Order::Unknown) => true,
        };
        let requirements = Requirements::default();
        self.read(base, &requirements)?;
        let step = Step {
            target,
            revision: base,
            base: None,
            out_of_order,
            requirements,
        };
        self.sender().carry_out(ours, step)
    }

    fn sender(&self) -> Sender<'_> {
        Sender {
            team: self.team,
            graph: self.graph,
            texts: self.texts,
        }
    }
}
