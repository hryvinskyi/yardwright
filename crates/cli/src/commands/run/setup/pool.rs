//! The pool of worktrees that the checkout lends, as its file says it and as it is changed for the person
//! who has the code of its terminal.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use yw_client::checkout::Checkout;
use yw_client::credentials::CredentialKey;
use yw_client::paths::plain;
use yw_client::state::WorktreeHoldRecord;
use yw_client::worktree_pool::{PoolChangeRefused, PoolEdit, PoolFile};
use yw_domain::item::SendingKey;
use yw_domain::run::RunKey;
use yw_domain::worktree::settings::{
    HeldWorktrees, PoolAnswer, PoolChange, PoolClosed, PoolDigest, PoolDraft, PoolFieldRefused,
    PoolRefusal, PoolWorktrees, StandingPool,
};
use yw_domain::worktree::{PoolId, WorktreeName};

use super::Setups;
use super::at_work::OpenRuns;
use super::changing::{COMPARES, Told, Unchanged, Unwritten, not_made, not_written, price_for};
use super::made::Made;
use crate::commands::worktree::pool::Pool;
use crate::failure::{Failure, sentence};

/// What of this checkout a page asks for here, as the terminal calls it.
const SUBJECT: &str = "The pool of worktrees here";

/// Where the worktrees of a pool and what this machine knows of them are found.
#[derive(Debug, Clone)]
pub(in super::super) struct Lender {
    /// The checkout that lends them.
    pub(in super::super) checkout: PathBuf,
    /// The state directory of yw.
    pub(in super::super) state: PathBuf,
}

impl Lender {
    /// The pool there is now.
    ///
    /// # Errors
    /// A [`Failure`] saying why the pool that is declared cannot be used.
    pub(in super::super) fn pool(&self) -> Result<Option<Pool>, Failure> {
        let checkout = Checkout::discover(&self.checkout)
            .map_err(|error| Failure::config("invalid_checkout", sentence(&error.to_string())))?;
        let Some(checkout) = checkout else {
            return Ok(None);
        };
        Ok(Pool::find(&checkout, &self.state)?.map(|(pool, _)| pool))
    }
}

/// Whether the worktree `name` can be worked in: it was prepared, and is not set aside since.
pub(in super::super) fn is_ready(pool: &Pool, name: &WorktreeName) -> bool {
    pool.is_prepared(name) && pool.files().broken(name).is_none()
}

/// A change that a page asks for.
pub(in super::super) struct PoolAsk {
    pub(in super::super) key: SendingKey,
    /// The pool the person was shown.
    pub(in super::super) seen: PoolDigest,
    pub(in super::super) wanted: Box<PoolDraft>,
    /// The runs the person was told it is in the way of.
    pub(in super::super) despite: BTreeSet<RunKey>,
}

/// What the server said of who holds the worktrees of a pool.
pub(in super::super) struct ServerSays {
    /// The project that it was asked as a member of. It knows of the worktrees of no other one.
    pub(in super::super) of: CredentialKey,
    pub(in super::super) pool: PoolId,
    /// Who holds which, in words, or why that is not known.
    pub(in super::super) holders: Result<BTreeMap<WorktreeName, String>, String>,
}

/// What the listener knows of the pool beside its file.
pub(in super::super) struct Beside {
    pub(in super::super) lender: Lender,
    /// Whether it has worktrees prepared.
    pub(in super::super) is_preparing: bool,
    /// `None` where the server was not asked.
    pub(in super::super) server: Option<ServerSays>,
}

/// What came of a change that was asked for.
pub(in super::super) struct PoolDone {
    pub(in super::super) answer: PoolAnswer,
    /// Whether there are worktrees now that are to be prepared.
    pub(in super::super) prepares: bool,
}

impl PoolDone {
    /// This `answer`, and no worktree to prepare.
    pub(in super::super) const fn nothing(answer: PoolAnswer) -> Self {
        Self {
            answer,
            prepares: false,
        }
    }
}

impl Beside {
    /// The pool of a file as a page is told it, with where the worktrees of the one before are `left_in`.
    fn standing(&self, found: Found, left_in: Option<String>) -> StandingPool {
        let worktrees = found.file.settings().map(|_| self.worktrees());
        let made = found.made.into_keys();
        found.file.standing(made, worktrees, left_in)
    }

    /// How far the worktrees are. Somebody else than the listener can be at one: a person, a take, or a
    /// process that a listener before this one began.
    fn worktrees(&self) -> PoolWorktrees {
        let mut worktrees = PoolWorktrees {
            ready: 0,
            preparing: self.is_preparing,
        };
        match self.lender.pool() {
            Ok(Some(pool)) => {
                for name in pool.names() {
                    // Looked at before whether it is ready: who is at it lets go of it once it is.
                    let is_locked = !is_ready(&pool, &name) && pool.is_locked(&name);
                    if is_ready(&pool, &name) {
                        worktrees.ready += 1;
                    } else {
                        worktrees.preparing |= is_locked;
                    }
                }
            }
            Ok(None) => {}
            Err(failure) => {
                tracing::debug!(code = failure.code, "the worktrees could not be counted");
            }
        }
        worktrees
    }

    /// Who holds the worktrees of the pool as it was before the `change`, by the records of this machine
    /// and by the server, whose word says more of the same one. `pool` is the one that stands.
    fn holders(
        &self,
        change: &PoolChange,
        pool: Option<&Pool>,
    ) -> Result<BTreeMap<WorktreeName, String>, Unchanged<PoolAnswer>> {
        let before = change.before.as_ref().map(|before| &before.pool);
        let server = self.server.as_ref();
        let Some(says) = server.filter(|says| Some(&says.pool) == before) else {
            return Err(not_written(
                "it was changed while the server was asked who holds its worktrees",
            ));
        };
        if pool.is_some_and(|pool| pool.project() != says.of) {
            return Err(not_written(
                "the checkout names another project now than when this listening began, and the server was asked for that one. End it and start yw run listen again",
            ));
        }
        let said = says.holders.as_ref().map_err(|why| {
            not_written(format!(
                "the server did not say who holds its worktrees: {why}"
            ))
        })?;
        let records = pool.map(|pool| pool.files().holds()).unwrap_or_default();
        let mut holders: BTreeMap<_, _> = records
            .into_iter()
            .map(|(name, record)| (name, holder_by(&record)))
            .collect();
        holders.extend(said.clone());
        Ok(holders)
    }
}

/// The pool as it was read.
struct Found {
    file: PoolFile,
    made: Made,
}

impl From<PoolRefusal> for Unchanged<PoolAnswer> {
    fn from(refusal: PoolRefusal) -> Self {
        Self::Told(PoolAnswer::Refused(refusal).into())
    }
}

impl From<PoolFieldRefused> for Unchanged<PoolAnswer> {
    fn from(refused: PoolFieldRefused) -> Self {
        PoolRefusal::Field(refused).into()
    }
}

impl From<Unwritten> for Unchanged<PoolAnswer> {
    fn from(unwritten: Unwritten) -> Self {
        match unwritten {
            Unwritten::Linked => PoolRefusal::Linked.into(),
            Unwritten::Failed(why) => Self::NotWritten(why),
        }
    }
}

/// What is told where there is no pool to speak of, nor a place for one: the reason stays here.
pub(in super::super) fn unusable(why: &str) -> Told<PoolAnswer> {
    Told {
        answer: PoolAnswer::Closed(PoolClosed::Unusable),
        news: Some(format!(
            "{SUBJECT} cannot be read or changed in the browser: {}",
            sentence(why)
        )),
    }
}

impl Setups {
    /// The pool as it stands.
    pub(in super::super) fn pool(&self, beside: &Beside) -> Told<PoolAnswer> {
        match self.found_pool() {
            Ok(found) => PoolAnswer::Stands(Box::new(beside.standing(found, None))).into(),
            Err(why) => unusable(&why),
        }
    }

    /// The pool of which the server has to say who holds its worktrees before the change `ask` can be
    /// made; `None` when it takes none away or is not made.
    pub(in super::super) fn pool_to_ask_about(&self, ask: &PoolAsk) -> Option<PoolId> {
        let found = self.found_pool().ok()?;
        let wanted = ask.wanted.parse().ok()?;
        let change = found.file.changed(&ask.seen, &wanted).ok()?.change;
        let is_asked = change.concerns_holders();
        let before = change.before.filter(|_| is_asked);
        before.map(|before| before.pool)
    }

    /// Has the pool be as a person wants it, or makes one. A change that was made under its key is not
    /// made again. The `runs`, and what this machine knows of the holders, are looked for during the turn
    /// to change the file.
    pub(in super::super) fn change_pool(
        &self,
        ask: &PoolAsk,
        beside: &Beside,
        runs: impl FnOnce() -> OpenRuns,
    ) -> Told<PoolDone> {
        self.changed_pool(ask, beside, runs)
            .unwrap_or_else(|unchanged| {
                let not_written = PoolAnswer::Refused(PoolRefusal::NotWritten);
                unchanged.told(SUBJECT, not_written).map(PoolDone::nothing)
            })
    }

    fn changed_pool(
        &self,
        ask: &PoolAsk,
        beside: &Beside,
        runs: impl FnOnce() -> OpenRuns,
    ) -> Result<Told<PoolDone>, Unchanged<PoolAnswer>> {
        let _turn = self.turn_at_the_pool()?;
        let found = match self.found_pool() {
            Ok(found) => found,
            Err(why) => return Err(Unchanged::Told(unusable(&why))),
        };
        let stands = |found| PoolAnswer::Stands(Box::new(beside.standing(found, None)));
        if found.made.has(&ask.key) {
            return Ok(PoolDone::nothing(stands(found)).into());
        }
        let edit = match found.file.changed(&ask.seen, &ask.wanted.parse()?) {
            Ok(edit) => edit,
            Err(PoolChangeRefused::Changed) => {
                return Err(PoolRefusal::Changed(Box::new(beside.standing(found, None))).into());
            }
            Err(PoolChangeRefused::Field(refused)) => return Err(refused.into()),
            Err(error @ PoolChangeRefused::Text(_)) => {
                return Err(not_written(format!("its file {error}")));
            }
        };
        if edit.fields.is_empty() {
            return Ok(PoolDone::nothing(stands(found)).into());
        }
        edit.root_can_be_used()?;
        let before = beside
            .lender
            .pool()
            .map_err(|error| not_written(error.message))?;
        if edit.change.concerns_holders() {
            let holders = beside.holders(&edit.change, before.as_ref())?;
            edit.change.held_by(&holders).map_err(held)?;
        }
        let in_the_way = edit
            .change
            .made_despite(&runs().with_own_trees(), &ask.despite)
            .map_err(PoolRefusal::RunsAtWork)?;
        let made = found.made.and(&ask.key);
        let file = (edit.file.path(), edit.file.text().to_owned());
        self.put(vec![file], &made)?;
        let left_in = before
            .filter(|_| edit.change.leaves_worktrees())
            .and_then(left_in);
        let news = news(&edit, left_in.as_deref(), &in_the_way);
        let (adds, tries_again) = (edit.change.adds_worktrees(), edit.changes_preparing());
        let (file, count) = (edit.file, edit.change.after.count);
        let standing = beside.standing(Found { file, made }, left_in);
        let ready = standing.worktrees.map_or(0, |worktrees| worktrees.ready);
        let prepares = adds || (tries_again && ready < count);
        Ok(Told {
            answer: PoolDone {
                answer: PoolAnswer::Stands(Box::new(standing)),
                prepares,
            },
            news: Some(news),
        })
    }

    /// The pool as its file says it now, or why it says none that can be shown.
    fn found_pool(&self) -> Result<Found, String> {
        let checkout = self.dirs.main_work_tree();
        let checkout = checkout.ok_or("the repository has no main work tree to lend any from")?;
        let file =
            PoolFile::at(&self.dirs, &plain(&checkout)).map_err(|error| error.to_string())?;
        Ok(Found {
            made: Made::beside(file.path()),
            file,
        })
    }
}

/// Who holds a worktree by the `record` of this machine.
fn holder_by(record: &WorktreeHoldRecord) -> String {
    let agent = record.agent.as_ref();
    let who = agent.map_or_else(
        || "a session".to_owned(),
        |agent| format!("the agent {agent}"),
    );
    match &record.purpose {
        Some(purpose) => format!("{who} for {purpose}"),
        None => who,
    }
}

/// The refusal for worktrees that are `held`. The terminal says besides how each is given back.
fn held(held: HeldWorktrees) -> Unchanged<PoolAnswer> {
    let each = held.all().iter().map(|worktree| {
        let name = &worktree.name;
        format!(
            " {name}: {}. Once nobody works in it, yw worktree release {name} gives it back.",
            worktree.holder
        )
    });
    let why = format!(
        "somebody holds worktrees of it.{}",
        each.collect::<String>()
    );
    Unchanged::Told(Told {
        answer: PoolAnswer::Refused(PoolRefusal::Held(held)),
        news: Some(not_made(SUBJECT, &why)),
    })
}

/// The directory in which worktrees of `pool` are or are being made, when there is one. Asked once the
/// file says another pool: a preparation reads it again when it has the lock.
fn left_in(pool: Pool) -> Option<String> {
    // The lock is looked at first: who has it lets go of it once the worktree is there.
    let is_or_will_be = |name| pool.is_locked(name) || pool.exists(name);
    let has_any = pool.names().iter().any(is_or_will_be);
    has_any.then(|| pool.settings().root.display().to_string())
}

/// What the terminal says of a change that was made although it is in the way of the runs `in_the_way`.
/// A command can hold what is not for a terminal's history, so the fields are named alone.
fn news(edit: &PoolEdit, left_in: Option<&str>, in_the_way: &BTreeSet<RunKey>) -> String {
    let fields: Vec<_> = edit.fields.iter().map(|field| field.as_str()).collect();
    let fields = fields.join(", ");
    let mut news = if edit.change.before.is_none() {
        format!(
            "A pool of worktrees was made here from the browser: {fields}. Every run that starts from now on works in one of them, from this terminal too."
        )
    } else {
        format!("{SUBJECT} was changed from the browser: {fields}.")
    };
    if let Some(dir) = left_in {
        news.push_str(&format!(
            " The worktrees it had are left in {dir}, with all that is in them."
        ));
    }
    news.push_str(&price_for(in_the_way, COMPARES));
    news
}

#[cfg(test)]
#[path = "pool_tests.rs"]
mod tests;
