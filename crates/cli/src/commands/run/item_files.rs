//! The files of a run's item for its agents: listed when the run starts, copied before its item is
//! claimed, copied again where a copy is missing when the run goes on, and removed once it is over.

use std::sync::atomic::{AtomicBool, Ordering};

use yw_client::ClientOptions;
use yw_client::api::ItemFile;
use yw_domain::ids::ItemId;
use yw_domain::run::order::ItemDigest;
use yw_run::FilesAtHand;
use yw_run_local::ItemFiles;

use super::journal::Journal;
use super::journal::record::Record;
use crate::context::Connection;
use crate::failure::{Failure, Kind};

/// The files of an item for a run of it.
pub(super) struct Listed {
    /// Those of the item itself. What a note shows is no part of what the item says to do, and
    /// anybody may add a note while the run goes on.
    pub files: Vec<ItemFile>,
    /// What the item said to do when they were listed, in short; none from a server that keeps no
    /// files.
    pub digest: Option<ItemDigest>,
}

/// The files of the item; none from a server that keeps none.
///
/// # Errors
/// The [`Failure`] of the call.
pub(super) async fn listed(connection: &Connection, item: ItemId) -> Result<Listed, Failure> {
    match connection.client.files(item).await {
        Ok(mut listed) => {
            listed.files.retain(|file| file.note.is_none());
            Ok(Listed {
                files: listed.files,
                digest: Some(listed.digest),
            })
        }
        Err(error) if error.code() == "server_too_old" => Ok(Listed {
            files: Vec::new(),
            digest: None,
        }),
        Err(error) => Err(connection.failed(error)),
    }
}

/// What the copy of a file is called: its id keeps two files of one name apart, also on a disk that
/// takes `A` for `a`.
fn name_of(file: &ItemFile) -> String {
    format!("{}-{}", file.id, file.name)
}

/// Copies each file of the item that this machine lacks, until somebody asks for the run to `stop`.
/// One that was removed from the item since is left out from then on, and its copy goes. A server
/// that is away, or that keeps no files, does not say that one was removed: the run goes on with the
/// copies it has.
///
/// # Errors
/// A [`Failure`] when the server refuses to list the files, or when one this machine lacks cannot be
/// read from the server or written here; the ones copied before it stay for the next time.
pub(super) async fn bring(
    connection: &Connection,
    journal: &Journal,
    record: &mut Record,
    stop: &AtomicBool,
) -> Result<(), Failure> {
    if record.files.is_empty() {
        return Ok(());
    }
    let copies = ItemFiles::beside(&journal.records());
    let item = record.item();
    match listed(connection, item).await {
        Ok(Listed {
            files,
            digest: Some(_),
        }) => leave_out_removed(&copies, journal, record, &files)?,
        Ok(Listed { digest: None, .. }) => journal.note("this server keeps no files of an item"),
        Err(failure) if failure.kind == Kind::Unreachable => journal.note(&format!(
            "the files of the item could not be listed ({})",
            failure.code
        )),
        Err(failure) => return Err(failure),
    }
    let mut lacking = record.files.clone();
    lacking.retain(|file| !copies.has(&name_of(file), file.size));
    if lacking.is_empty() {
        return Ok(());
    }
    let client = connection.client.separate(ClientOptions::for_files())?;
    for file in lacking {
        if stop.load(Ordering::Relaxed) {
            return Ok(());
        }
        match client.file_content(item, &file).await {
            Ok(content) => copies
                .put(&name_of(&file), &content)
                .map_err(|error| uncopied(&error))?,
            Err(error) if error.code() == "not_found" => {
                record.files.retain(|kept| kept.id != file.id);
                journal.note(&format!("file {} is on the item no more", file.id));
            }
            Err(error) => return Err(Failure::from(error)),
        }
    }
    Ok(())
}

/// Leaves out the files of the run that are not among those `there`, and removes their copies.
fn leave_out_removed(
    copies: &ItemFiles,
    journal: &Journal,
    record: &mut Record,
    there: &[ItemFile],
) -> Result<(), Failure> {
    let (kept, gone): (Vec<_>, Vec<_>) = std::mem::take(&mut record.files)
        .into_iter()
        .partition(|file| there.iter().any(|now| now.id == file.id));
    record.files = kept;
    for file in gone {
        copies
            .take_out(&name_of(&file))
            .map_err(|error| uncopied(&error))?;
        journal.note(&format!("file {} is on the item no more", file.id));
    }
    Ok(())
}

fn uncopied(error: &std::io::Error) -> Failure {
    Failure::config(
        "item_files_unwritable",
        format!("The copies of the item's files on this machine could not be kept: {error}."),
    )
}

/// What the run's agents are told of the files; none when the item has none.
///
/// # Errors
/// A [`Failure`] when the copies are not there.
pub(super) fn at_hand(journal: &Journal, record: &Record) -> Result<Option<FilesAtHand>, Failure> {
    if record.files.is_empty() {
        return Ok(None);
    }
    let folder = ItemFiles::beside(&journal.records()).folder();
    Ok(Some(FilesAtHand {
        folder: folder.map_err(|error| uncopied(&error))?,
        names: record.files.iter().map(name_of).collect(),
    }))
}

/// Removes the copies of a run that is over. Copies that cannot be removed now are removed when the
/// run is looked at the next time.
pub(super) fn clear(journal: &Journal, record: &Record) {
    if record.progress.run.state().is_open() {
        return;
    }
    if let Err(error) = ItemFiles::beside(&journal.records()).remove() {
        tracing::debug!(%error, "the copies of an item's files could not be removed");
        journal.note("item_files_left");
    }
}
