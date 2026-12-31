//! Making a view hold the files that its source lists.

pub(crate) mod files;
mod preparing;
mod writing;

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use files::{Member, members};
use preparing::{Job, prepare_all};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use yw_code_model::adapter::AdapterProgram;
use yw_code_model::digest::Digest;
use yw_code_model::names::{Language, RelativePath};
use yw_code_model::snapshot::ResolverVersion;

use crate::codec::digest;
use crate::error::StoreError;
use crate::evidence;
use crate::facts::{self, Recipe};
use crate::key::{ViewKey, ViewName};
use crate::report::{Reason, SyncReport};
use crate::source::{Extractor, ListedFile, Listing, Versions, ViewSource};
use crate::view::{self, View};

/// How many bytes of facts are made before others are kept from writing. The files that a person or an
/// agent changes at one time are far fewer; of a whole repository the rest is made while the first are
/// written.
const MOST_AHEAD: usize = 32 * 1024 * 1024;

/// What a synchronisation is asked to do.
pub(crate) struct Order<'a> {
    pub(crate) key: &'a ViewKey,
    /// A view whose word is taken for the facts of the same files.
    pub(crate) base: Option<&'a ViewKey>,
    pub(crate) source: &'a dyn ViewSource,
    pub(crate) extractor: &'a dyn Extractor,
    /// Whether every file is to be parsed, whatever is known.
    pub(crate) requested: bool,
    /// The programs whose word counts; none when that of all of them does.
    pub(crate) allowed: Option<&'a [AdapterProgram]>,
}

/// An order with what its source and its extractor said once.
struct Task<'a> {
    order: &'a Order<'a>,
    listing: &'a Listing,
    versions: &'a Versions,
}

impl Task<'_> {
    /// Fails when the files are no longer those of the listing.
    fn is_still(&self) -> Result<(), StoreError> {
        if self.order.source.is_still(self.listing)? {
            Ok(())
        } else {
            Err(StoreError::Moved)
        }
    }

    /// Whether the word of every program that spoke of the view counts.
    fn allows_all(&self, db: &Connection, view: i64) -> rusqlite::Result<bool> {
        let Some(allowed) = self.order.allowed else {
            return Ok(true);
        };
        let heard = evidence::programs_heard(db, view)?;
        Ok(heard.iter().all(|program| allowed.contains(program)))
    }
}

/// Synchronises a view in one transaction: others see the old view or the new one.
pub(crate) fn synchronise(
    db: &mut Connection,
    order: &Order<'_>,
) -> Result<SyncReport, StoreError> {
    if order.base.is_some_and(|base| base.shelf != order.key.shelf) {
        return Err(StoreError::OtherShelf);
    }
    let listing = order.source.list()?;
    let versions = versions_of(&listing, order.extractor)?;
    let task = Task {
        order,
        listing: &listing,
        versions: &versions,
    };
    let (plan, state) = {
        // Most questions find nothing to do, and that is told without waiting for a writer.
        let reading = db.transaction()?;
        (Plan::make(&reading, &task)?, state(&reading)?)
    };
    if plan.is_done {
        if let (ViewName::Revision(_), Some(view)) = (&order.key.name, &plan.view) {
            note(db, view.id);
        }
        return Ok(plan.report);
    }
    if let Some(report) = read_first(db, &task, plan, state)? {
        return Ok(report);
    }
    // Somebody else wrote meanwhile. Now nobody can.
    let writing = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let mut plan = Plan::make(&writing, &task)?;
    if plan.is_done {
        return Ok(plan.report);
    }
    let jobs = std::mem::take(&mut plan.jobs);
    prepare_all(&task, &jobs, |files| {
        let report = plan.write(&writing, &task, &jobs, files)?;
        task.is_still()?;
        writing.commit()?;
        Ok(report)
    })
}

/// Notes that the view of a commit was asked about although there was nothing to do. Nobody waits for
/// it: while somebody else writes there is no note, and the view may be the next one that is forgotten,
/// even before it is read. Whoever reads it then has to bring it in once more.
fn note(db: &Connection, view: i64) {
    let noted = view::is_overtaken(db, view).and_then(|is_overtaken| {
        if is_overtaken {
            db.busy_timeout(Duration::ZERO)?;
            view::is_asked(db, view)?;
        }
        Ok(())
    });
    match noted {
        Ok(()) | Err(_) => {}
    }
}

/// Reads the files before others are kept from writing, all of them when they are not too many. Gives
/// none when what somebody else wrote meanwhile calls for other files than those that were read.
fn read_first(
    db: &mut Connection,
    task: &Task<'_>,
    mut plan: Plan<'_>,
    before: i64,
) -> Result<Option<SyncReport>, StoreError> {
    let jobs = std::mem::take(&mut plan.jobs);
    prepare_all(task, &jobs, |files| {
        let is_all = files.fetch(MOST_AHEAD)?;
        if is_all {
            task.is_still()?;
        }
        let writing = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if state(&writing)? != before {
            plan = Plan::make(&writing, task)?;
            if plan.is_done {
                return Ok(Some(plan.report));
            }
            let serve = |(job, later): (&Job<'_>, &Job<'_>)| job.serves(later);
            if plan.jobs.len() != jobs.len() || !jobs.iter().zip(&plan.jobs).all(serve) {
                return Ok(None);
            }
        }
        let report = plan.write(&writing, task, &jobs, files)?;
        if !is_all {
            task.is_still()?;
        }
        writing.commit()?;
        Ok(Some(report))
    })
}

/// A number that is another one after anybody else wrote to the store.
fn state(db: &Transaction<'_>) -> rusqlite::Result<i64> {
    db.pragma_query_value(None, "data_version", |row| row.get(0))
}

/// The rules for the languages that the listing holds.
fn versions_of(listing: &Listing, extractor: &dyn Extractor) -> Result<Versions, StoreError> {
    let Versions {
        facts,
        mut grammars,
    } = extractor.versions();
    let languages: BTreeSet<&Language> = listing.files.iter().map(|file| &file.language).collect();
    if let Some(unknown) = languages
        .iter()
        .find(|language| !grammars.contains_key(**language))
    {
        return Err(StoreError::Language((**unknown).clone()));
    }
    grammars.retain(|language, _| languages.contains(language));
    Ok(Versions { facts, grammars })
}

/// A file as the view is to hold it.
struct Wanted<'a> {
    listed: &'a ListedFile,
    before: Option<Member>,
    /// The job that reads it; none when what the view holds of it is taken as it is.
    job: Option<usize>,
}

/// What there is to do, as far as that is known before a file is read.
struct Plan<'a> {
    view: Option<View>,
    /// The files in the order of their paths.
    wanted: Vec<Wanted<'a>>,
    /// The files that have to be read, in the same order.
    jobs: Vec<Job<'a>>,
    /// The files that go.
    gone: BTreeMap<RelativePath, Member>,
    reasons: BTreeMap<Reason, u64>,
    report: SyncReport,
    /// Whether the view is already what it is to be.
    is_done: bool,
}

impl<'a> Plan<'a> {
    fn make(db: &Connection, task: &Task<'a>) -> Result<Self, StoreError> {
        let view = View::find(db, task.order.key)?;
        let base = match task.order.base {
            Some(key) => View::find(db, key)?,
            None => None,
        };
        let known = Known {
            db,
            task,
            reasons: reasons_for_all(view.as_ref(), task),
            view: view.as_ref(),
            shelf: view::shelf(db, &task.order.key.shelf)?,
            base: base.filter(|base| base.versions.facts == task.versions.facts),
        };
        let mut gone = match &view {
            Some(view) => members(db, view.id)?,
            None => BTreeMap::new(),
        };
        let files = task.listing.files.iter();
        let listed: BTreeMap<_, _> = files.map(|file| (&file.path, file)).collect();
        let mut wanted = Vec::with_capacity(listed.len());
        let mut jobs = Vec::new();
        let mut report = SyncReport::default();
        for listed in listed.into_values() {
            let before = gone.remove(&listed.path);
            let job = known.job(listed, before.as_ref())?;
            let place = job.is_some().then_some(jobs.len());
            jobs.extend(job);
            if place.is_none() {
                if before.as_ref().is_some_and(|before| before.lent) {
                    report.from_base += 1;
                } else {
                    report.reused += 1;
                }
            }
            wanted.push(Wanted {
                listed,
                before,
                job: place,
            });
        }
        let reasons = known.reasons;
        let is_done = match &view {
            Some(view) if reasons.is_empty() && gone.is_empty() && jobs.is_empty() => {
                view.is_of(db, task.listing)? && task.allows_all(db, view.id)?
            }
            _ => false,
        };
        Ok(Self {
            view,
            wanted,
            jobs,
            gone,
            reasons,
            report,
            is_done,
        })
    }
}

/// The reasons that hold for the view as a whole, each with no file yet.
fn reasons_for_all(view: Option<&View>, task: &Task<'_>) -> BTreeMap<Reason, u64> {
    let Some(view) = view else {
        return BTreeMap::new();
    };
    let other_grammar = view.versions.grammars.iter().any(|(language, grammar)| {
        let now = task.versions.grammars.get(language);
        now.is_some_and(|now| now != grammar)
    });
    [
        (Reason::Requested, task.order.requested),
        (Reason::Selection, view.selection != task.listing.selection),
        (
            Reason::FactsVersion,
            view.versions.facts != task.versions.facts,
        ),
        (Reason::Grammar, other_grammar),
        (Reason::Resolver, view.resolver != ResolverVersion::CURRENT),
    ]
    .into_iter()
    .filter(|(_, holds)| *holds)
    .map(|(reason, _)| (reason, 0))
    .collect()
}

/// What the store knows before the files are read.
struct Known<'t, 'a> {
    db: &'t Connection,
    task: &'t Task<'a>,
    reasons: BTreeMap<Reason, u64>,
    view: Option<&'t View>,
    shelf: Option<i64>,
    /// The base, if its facts were made by the present rules.
    base: Option<View>,
}

impl<'a> Known<'_, 'a> {
    /// What has to be done to know the facts of a file; none when it stays as it is.
    fn job(
        &self,
        listed: &'a ListedFile,
        before: Option<&Member>,
    ) -> Result<Option<Job<'a>>, StoreError> {
        let Some(grammar) = self.task.versions.grammars.get(&listed.language) else {
            return Err(StoreError::Language(listed.language.clone()));
        };
        let distrust = before.and_then(|_| self.distrust(&listed.language));
        // Under other rules of selection, and when somebody asks for it, nothing that is known counts.
        let anew = matches!(distrust, Some(Reason::Requested | Reason::Selection));
        let lent = if anew { None } else { self.lent(listed)? };
        if let Some(before) = before
            && before.stamp == listed.stamp
            && before.language == listed.language
            && distrust.is_none()
            && (!before.lent || lent == Some((before.content, before.facts)))
        {
            return Ok(None);
        }
        let recipe = self.shelf.filter(|_| !anew).map(|shelf| Recipe {
            shelf,
            path: &listed.path,
            language: &listed.language,
            version: self.task.versions.facts,
            grammar,
        });
        Ok(Some(Job {
            listed,
            grammar,
            reason: distrust.unwrap_or(Reason::Changed),
            parsed: match recipe {
                Some(recipe) => recipe.parsed(self.db)?,
                None => Vec::new(),
            },
            lent,
        }))
    }

    /// Why a file has to be parsed although it may not have changed. The first reason counts.
    fn distrust(&self, language: &Language) -> Option<Reason> {
        for reason in [Reason::Requested, Reason::Selection, Reason::FactsVersion] {
            if self.reasons.contains_key(&reason) {
                return Some(reason);
            }
        }
        let before = self.view?.versions.grammars.get(language)?;
        (self.task.versions.grammars.get(language) != Some(before)).then_some(Reason::Grammar)
    }

    /// The content that the base has at a path with the facts it names for it, if they were made by
    /// the present rules. Facts whose words are known elsewhere only are not taken: the file is here, and
    /// its words are found once it is read.
    fn lent(&self, listed: &ListedFile) -> rusqlite::Result<Option<(Digest, i64)>> {
        let Some(base) = &self.base else {
            return Ok(None);
        };
        let language = &listed.language;
        if base.versions.grammars.get(language) != self.task.versions.grammars.get(language) {
            return Ok(None);
        }
        let lent: Option<(Digest, i64)> = self
            .db
            .prepare_cached(
                "SELECT content, facts FROM files WHERE view = ?1 AND path = ?2 AND language = ?3",
            )?
            .query_row(
                params![base.id, listed.path.as_str(), language.as_str()],
                |row| Ok((digest(row, 0)?, row.get(1)?)),
            )
            .optional()?;
        Ok(match lent {
            Some((_, facts)) if facts::are_wordless(self.db, base.shelf, facts)? => None,
            lent => lent,
        })
    }
}
