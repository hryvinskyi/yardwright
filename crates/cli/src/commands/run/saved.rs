//! What is written down of a run: read before its work, and written as the work goes on.

use std::time::Instant;

use yw_client::private_file::Principal;
use yw_run::RunKey;
use yw_run_local::{Stage, StageEvent, StageMetric};

use super::super::journal::Journal;
use super::super::journal::envelope::Unread;
use super::super::journal::record::Record;
use super::super::report::ReportedWork;
use super::refusals::{driven, no_run, unwritable};
use super::telling::describe;
use crate::context::{Connection, Context};
use crate::failure::{Failure, sentence};

pub(super) async fn lock_run(
    connection: &Connection,
    journal: &Journal,
    key: &RunKey,
) -> Result<ReportedWork, Failure> {
    ReportedWork::take_in_turn(connection, journal)
        .await
        .map_err(|error| unwritable(key, &error))?
        .ok_or_else(|| driven(key, journal.driver()))
}

pub(super) fn read(journal: &Journal, key: &RunKey) -> Result<Record, Failure> {
    journal.read().map_err(|unread| match unread {
        Unread::Newer(newer) => newer.refusal(),
        Unread::Broken(error) if error.kind() == std::io::ErrorKind::NotFound => no_run(key),
        Unread::Broken(error) => Failure::config(
            "unreadable_run",
            sentence(&format!("run {} cannot be read: {error}", key.as_str())),
        ),
    })
}

pub(super) fn checkpoint(journal: &Journal, record: &Record) -> Result<(), Failure> {
    journal
        .write(record)
        .map_err(|error| unwritable(record.progress.run.key(), &error))?;
    journal.note(&describe(record));
    Ok(())
}

pub(super) fn begin_stage(
    journal: &Journal,
    record: &mut Record,
    stage: Stage,
) -> Result<(StageMetric, Instant), Failure> {
    let metric = StageMetric::started(stage, record.progress.run.fixes(), None);
    record.stage(StageEvent::Started(metric.clone()));
    journal
        .write(record)
        .map_err(|error| unwritable(record.progress.run.key(), &error))?;
    Ok((metric, Instant::now()))
}

pub(super) fn principal(ctx: &Context) -> Principal {
    Principal::from_env(&|name| ctx.var(name))
}
