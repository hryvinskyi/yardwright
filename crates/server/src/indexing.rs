//! The search indexer as a background task: a pass every [`INDEX_EVERY`], and one shortly after
//! members write, once the burst of writes has gone quiet for [`QUIET_FOR`], so what they change
//! is searchable within seconds without a pass per write.
//!
//! After a pass over the items, the index of the notes is brought up to what they say, and the links in
//! them are looked at. Then, until
//! the next pass, notes and the definitions of the published code are given their vectors, a portion
//! of the one and a portion of the other in turn. A write ends this after the portions that are under
//! way.

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::broadcast;
use tokio::sync::broadcast::error::{RecvError, TryRecvError};
use tokio::time::Instant;

use yw_code_team::DescribeDefinitions;
use yw_knowledge::{CheckLinks, IndexNotes};
use yw_search::Indexer;

use crate::adapters::Wakeup;
use crate::stream::StopSignal;

/// How often the indexer runs when nothing wakes it.
pub const INDEX_EVERY: Duration = Duration::from_secs(10);

/// How long the writes that woke the indexer must have stopped before it runs.
pub const QUIET_FOR: Duration = Duration::from_millis(250);

/// What the indexer does when the items are done.
#[derive(Default)]
pub struct AfterItems {
    /// The notes, when the server finds them.
    pub notes: Option<IndexNotes>,
    /// The links in the notes, when the server finds the notes.
    pub links: Option<CheckLinks>,
    /// The definitions of the published code, when they are found by meaning.
    pub definitions: Option<DescribeDefinitions>,
}

/// What woke the indexer.
enum Woken {
    /// Its schedule, or a write.
    Run,
    /// The stop.
    Stop,
}

/// Indexes every `every`, and after each burst of writes `wakeups` announces, until `stop` is
/// given. A pass already running when the stop comes is finished first. Each pass that indexed
/// something logs the model and how many items it indexed and embedded; a project that fails is
/// logged and the others are indexed.
///
/// After a pass it goes on with `after`, as long as nothing wakes it and `stop` is not given. Once the
/// definitions are done or have failed, they are looked through again after `every`.
pub async fn run_indexer(
    indexer: Arc<Indexer>,
    mut after: AfterItems,
    every: Duration,
    mut wakeups: broadcast::Receiver<Wakeup>,
    mut stop: StopSignal,
) {
    match indexer.model() {
        Some(model) => {
            tracing::info!(every_s = every.as_secs(), model = %model, "the search indexer is scheduled");
        }
        None => {
            tracing::info!(
                every_s = every.as_secs(),
                "the search indexer is scheduled; matching by meaning is off, items are matched by their words"
            );
        }
    }
    let mut listening = true;
    let mut due = Instant::now();
    loop {
        let woken = tokio::select! {
            () = tokio::time::sleep(every) => Woken::Run,
            woke = wakeups.recv(), if listening => {
                if matches!(woke, Err(RecvError::Closed)) {
                    listening = false;
                }
                quiet(&mut wakeups, &mut stop).await
            }
            () = stop.stopped() => Woken::Stop,
        };
        if matches!(woken, Woken::Stop) {
            return;
        }
        index(&indexer).await;
        let is_wanted = || !wakeups.is_empty() || stop.is_given();
        let mut notes = after.notes.as_mut();
        if let Some(notes) = notes.as_mut() {
            read_notes(notes, is_wanted).await;
        }
        if let Some(links) = after.links.as_mut() {
            check_links(links, is_wanted).await;
        }
        let is_due = Instant::now() >= due;
        let mut definitions = after.definitions.as_mut().filter(|_| is_due);
        if let Some(some) = definitions.as_mut()
            && !look_for_definitions(some).await
        {
            definitions = None;
            due = Instant::now() + every;
        }
        while notes.is_some() || definitions.is_some() {
            if let Some(some) = notes.as_mut()
                && !describe_notes(some).await
            {
                notes = None;
            }
            if let Some(some) = definitions.as_mut()
                && !describe_definitions(some).await
            {
                definitions = None;
                due = Instant::now() + every;
            }
            if is_wanted() {
                break;
            }
        }
    }
}

/// Brings the index up to what the notes say now, until the indexer is wanted for something else. One
/// portion is looked through in any case, so that writes which never pause do not hold this back for
/// good.
async fn read_notes(notes: &mut IndexNotes, is_wanted: impl Fn() -> bool) {
    if let Err(error) = notes.look().await {
        tracing::error!(error = ?error, "the index of the notes could not be held against the projects");
        return;
    }
    let mut indexed = 0;
    while let Some(portion) = notes.read_next().await {
        match portion.notes {
            Ok(notes) => indexed += notes,
            Err(error) => {
                tracing::error!(project = %portion.project, error = ?error, "the index of a project's notes could not be brought up to date; the next pass tries again");
            }
        }
        if is_wanted() {
            break;
        }
    }
    if indexed > 0 {
        tracing::info!(indexed, "the index of the notes was brought up to date");
    }
    if let Err(error) = notes.purge_when_due().await {
        tracing::error!(error = ?error, "the words of changed notes could not be taken out of the file of the index");
    }
}

/// Looks at the links of changed notes, until the indexer is wanted for something else. As with the notes, one
/// portion is looked at in any case.
async fn check_links(links: &mut CheckLinks, is_wanted: impl Fn() -> bool) {
    if let Err(error) = links.look().await {
        tracing::error!(error = ?error, "the links in the notes could not be looked at");
        return;
    }
    while let Some((project, checked)) = links.check_next().await {
        if let Err(error) = checked {
            tracing::error!(project = %project, error = ?error, "the links in a project's notes could not be looked at; the next pass tries again");
        }
        if is_wanted() {
            break;
        }
    }
}

/// Gives a portion of notes their vectors, and says whether there may be more to do now.
async fn describe_notes(notes: &mut IndexNotes) -> bool {
    match notes.describe_next().await {
        Ok(is_more) => is_more,
        Err(error) => {
            tracing::error!(error = ?error, "notes could not be given their vectors; the next pass tries again");
            false
        }
    }
}

/// Looks for the definitions there are, and says whether that worked.
async fn look_for_definitions(definitions: &mut DescribeDefinitions) -> bool {
    match definitions.look().await {
        Ok(failed) => {
            for (project, error) in failed {
                tracing::error!(project = %project, code = error.code(), error = ?error, "the definitions of a project could not be looked through for matching by meaning");
            }
            true
        }
        Err(error) => {
            tracing::error!(code = error.code(), error = ?error, "the published code could not be looked through for matching by meaning");
            false
        }
    }
}

/// Gives a batch of definitions their vectors, and says whether there may be more to do now.
async fn describe_definitions(definitions: &mut DescribeDefinitions) -> bool {
    match definitions.step().await {
        Ok(is_more) => is_more,
        Err(error) => {
            tracing::error!(code = error.code(), error = ?error, "definitions of the published code could not be given their vectors; the next pass tries again");
            false
        }
    }
}

/// Waits until no wake-up came for [`QUIET_FOR`], or the stop.
async fn quiet(wakeups: &mut broadcast::Receiver<Wakeup>, stop: &mut StopSignal) -> Woken {
    loop {
        tokio::select! {
            () = tokio::time::sleep(QUIET_FOR) => {}
            () = stop.stopped() => return Woken::Stop,
        }
        let mut more = false;
        while let Ok(_) | Err(TryRecvError::Lagged(_)) = wakeups.try_recv() {
            more = true;
        }
        if !more {
            return Woken::Run;
        }
    }
}

async fn index(indexer: &Indexer) {
    match indexer.execute().await {
        Ok(report) => {
            for (project, error) in &report.failed {
                tracing::error!(project = %project, code = error.code(), error = ?error, "the search index of a project could not be brought up to date");
            }
            if report.indexed + report.embedded > 0 {
                let model = indexer.model();
                tracing::info!(
                    model = model.as_ref().map(ToString::to_string),
                    indexed = report.indexed,
                    embedded = report.embedded,
                    "the search index was brought up to date"
                );
            }
        }
        Err(error) => {
            tracing::error!(code = error.code(), error = ?error, "the search indexer could not list the projects");
        }
    }
}
