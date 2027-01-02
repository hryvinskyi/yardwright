//! The listing of the runs on this machine, each settled and told to the server on the way.

use std::fmt::Write as _;

use serde::Serialize;
use time::OffsetDateTime;
use tokio::sync::OnceCell;

use yw_client::credentials::CredentialKey;
use yw_client::state::StateDir;
use yw_run_local::LentPlace;

use super::super::agent_copies;
use super::super::journal::Journal;
use super::super::journal::envelope::{NewerRun, Unread};
use super::super::journal::record::Record;
use super::super::report::{LastWord, ReportedWork, is_unheard, settle_in_turn};
use super::cleaning::left_standing;
use super::passing::{give_back_later, owes_it_back};
use super::printed;
use super::reviewed::{Seen, waits_for_a_review};
use super::saved::principal;
use super::telling::{
    NewerSummary, Summary, newer_line, newer_summary, standing_line, summary, write_stages,
};
use crate::context::{Connection, Context};
use crate::failure::Failure;

/// A run that the listing names.
enum Listed {
    Run {
        record: Box<Record>,
        /// Whether another process is at it.
        is_driven: bool,
        /// The places that still stand for it though its work has gone from them.
        left: Vec<LentPlace>,
    },
    /// One of a newer yw, which is left as it is and of which the server is told nothing.
    Newer(NewerRun),
}

/// What a program reads of a listed run.
#[derive(Serialize)]
#[serde(untagged)]
enum ListedSummary<'a> {
    Run(Box<RunSummary<'a>>),
    Newer(NewerSummary<'a>),
}

#[derive(Serialize)]
struct RunSummary<'a> {
    #[serde(flatten)]
    run: Summary<'a>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    places_left: Vec<PlaceLeft<'a>>,
}

/// A place that is to be given up once more.
#[derive(Serialize)]
struct PlaceLeft<'a> {
    executor: &'a str,
    name: &'a str,
    #[serde(with = "time::serde::rfc3339")]
    since: OffsetDateTime,
}

impl<'a> PlaceLeft<'a> {
    fn of(place: &'a LentPlace) -> Self {
        Self {
            executor: place.executor.as_str(),
            name: &place.name,
            since: place.since,
        }
    }
}

impl Listed {
    /// The run of `journal` as it stands now; `None` when it cannot be read. Who is at it is asked
    /// first, so that the record holds all that a process did before it ended.
    fn now(journal: &Journal) -> Option<Self> {
        let is_driven = journal.driver().is_some();
        match journal.read() {
            Ok(mut record) => {
                if !is_driven {
                    record.interrupt_stage();
                }
                Some(Self::Run {
                    left: left_standing(journal, &record),
                    record: Box::new(record),
                    is_driven,
                })
            }
            Err(Unread::Newer(newer)) => Some(Self::Newer(newer)),
            Err(Unread::Broken(error)) => {
                tracing::debug!(%error, run = %journal.key(), "a run's journal could not be read");
                None
            }
        }
    }

    fn summary(&self) -> ListedSummary<'_> {
        match self {
            Self::Run { record, left, .. } => ListedSummary::Run(Box::new(RunSummary {
                run: summary(record),
                places_left: left.iter().map(PlaceLeft::of).collect(),
            })),
            Self::Newer(newer) => ListedSummary::Newer(newer_summary(newer)),
        }
    }

    fn text(&self) -> String {
        match self {
            Self::Run {
                record,
                is_driven,
                left,
            } => {
                let mut shown = standing_line(record, *is_driven);
                shown.push('\n');
                let key = record.progress.run.key();
                for place in left {
                    let _ = writeln!(
                        shown,
                        "  The place {} of the executor '{}' still stands. yw run resume {key} gives it up.",
                        place.name, place.executor
                    );
                }
                write_stages(&mut shown, record);
                shown
            }
            Self::Newer(newer) => newer_line(newer) + "\n",
        }
    }
}

/// Lists the runs on this machine, settles each whose pull request was merged or closed, and tells
/// the server where the runs stand of which it has not heard.
///
/// # Errors
/// A [`Failure`] when local settings or settlement cannot be read or recorded.
pub async fn status(ctx: &Context) -> Result<(), Failure> {
    let locations = ctx.locations()?;
    let scope = match ctx.checkout()? {
        Some(checkout) => Some(CredentialKey {
            server: checkout.config().server.clone(),
            project: checkout.config().project.clone(),
        }),
        None => ctx.credentials()?.sole_key().map_err(|_| {
            Failure::config(
                "unreadable_credentials",
                "The project sign-in could not be read.",
            )
        })?,
    };
    let journals = scope.map_or_else(Vec::new, |key| {
        let state = StateDir::new(locations.state_dir(), &key);
        Journal::all(state.runs(), &principal(ctx))
    });
    // Asked for by the first run that needs it, and once: a server away for one is away for all.
    let connection = OnceCell::new();
    let mut patience = LastWord::WITHOUT_PICTURES;
    // The run that was told of longest ago has its turn first: one that takes all the time there is
    // keeps the others back once.
    let mut in_turn: Vec<&Journal> = journals.iter().collect();
    in_turn.sort_by_cached_key(|journal| journal.last_told());
    let mut settled = Vec::new();
    for journal in in_turn {
        let Ok(mut current) = journal.read() else {
            continue;
        };
        if journal.driver().is_none() {
            current.interrupt_stage();
            agent_copies::clear(journal, &current);
            printed::delete_old(journal, &current);
        }
        if owes_it_back(&current) && journal.driver().is_none() {
            let server = connection.get_or_init(|| async { ctx.connect().await.ok() });
            if let Some(connection) = server.await {
                give_back_later(connection, journal).await;
                let Ok(now) = journal.read() else {
                    continue;
                };
                current = now;
            }
        }
        let waits = waits_for_a_review(&current);
        let turn = waits
            .then(|| journal.look())
            .transpose()
            .unwrap_or_else(|error| {
                tracing::debug!(error = %error, "a run's pull request could not be looked at in turn");
                None
            })
            .flatten();
        // The process whose turn it is needs the hold on the run next, and says all that is due.
        if waits && turn.is_none() {
            continue;
        }
        let seen = if waits {
            let server = connection.get_or_init(|| async { ctx.connect().await.ok() });
            server
                .await
                .as_ref()
                .and_then(|_| Seen::of(&current, journal))
        } else {
            None
        };
        settled.push(journal);
        if seen.is_none() && (patience.is_over() || !is_unheard(journal, &current)) {
            continue;
        }
        // What was seen is not lost to a process that only tells the server of the run.
        let driving = if seen.is_some() {
            settle_in_turn(journal).await
        } else {
            journal.settle()
        };
        let driving = match driving {
            Ok(Some(driving)) => driving,
            Ok(None) => continue,
            Err(error) => {
                tracing::debug!(error = %error, "a run's journal could not be locked");
                continue;
            }
        };
        let mut record = match journal.read() {
            Ok(record) => record,
            Err(error) => {
                tracing::debug!(error = %error, "a run's journal could not be read");
                continue;
            }
        };
        record.interrupt_stage();
        let server = connection.get_or_init(|| async { ctx.connect().await.ok() });
        if let Some(connection) = server.await {
            if let Some(seen) = seen {
                seen.settle(connection, journal, &mut record).await?;
            }
            if !patience.is_over() && is_unheard(journal, &record) {
                patience = ReportedWork::new(connection, journal, driving).finish(patience);
            }
        }
    }
    settled.retain(|journal| journal.wants_pictures());
    if !settled.is_empty() {
        let server = connection.get_or_init(|| async { ctx.connect().await.ok() });
        if let Some(connection) = server.await {
            send_pictures(connection, settled);
        }
    }
    let listed: Vec<Listed> = journals.iter().filter_map(Listed::now).collect();
    let summaries: Vec<_> = listed.iter().map(Listed::summary).collect();
    ctx.printer.show(&summaries, || {
        if listed.is_empty() {
            return "No runs on this machine.".to_owned();
        }
        let texts: Vec<_> = listed.iter().map(Listed::text).collect();
        texts.join("\n")
    });
    Ok(())
}

/// Sends the pictures that the server waits for of the runs in `journals`, one run after the other.
fn send_pictures(connection: &Connection, journals: Vec<&Journal>) {
    LastWord::PICTURES.one_by_one(journals, |journal, patience| {
        let telling = ReportedWork::to_tell(connection, journal);
        telling.map_or(patience, |telling| telling.finish(patience))
    });
}
