//! The files of a work item: `file add`, `file list`, `file get` and `file remove`, and the ones a
//! note is sent with.
//!
//! A file goes and comes through a client with limits of its own. Its failure says nothing about
//! whether the server answers an ordinary request, so it is never remembered as an unreachable
//! server, which would let the hooks pass edits without asking.
//!
//! The key of a sending is made from what is sent, so a command run again after a lost answer finds
//! what the first one stored.

use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

use serde::Serialize;
use sha2::{Digest as _, Sha256};
use yw_client::api::{ItemFile, NewFile};
use yw_client::paths::names_a_device;
use yw_client::{Client, ClientError, ClientOptions};
use yw_domain::ids::ItemId;
use yw_domain::item::{AttachedFile, FileName, FileRefused, FileSize, SendingKey};

use crate::cli::{FileAddArgs, FileCommand, FileGetArgs, FileListArgs, FileRemoveArgs};
use crate::context::{Connection, Context};
use crate::failure::{Failure, sentence};

/// Runs a command about a work item's files.
///
/// # Errors
/// The [`Failure`] of the command.
pub async fn run(command: FileCommand, ctx: &Context) -> Result<(), Failure> {
    match command {
        FileCommand::Add(args) => add(args, ctx).await,
        FileCommand::List(args) => list(args, ctx).await,
        FileCommand::Get(args) => get(args, ctx).await,
        FileCommand::Remove(args) => remove(args, ctx).await,
    }
}

/// The files a command attached.
#[derive(Serialize)]
struct Added<'a> {
    files: Vec<&'a ItemFile>,
}

/// Attaches files to an item, in the order given; one that is refused ends the command, and those
/// before it stay attached.
async fn add(args: FileAddArgs, ctx: &Context) -> Result<(), Failure> {
    let connection = ctx.connect().await?;
    let item = connection.resolve(&args.key).await?;
    let sent = send(&connection, item, &args.paths, None).await?;
    if !sent.files.is_empty() {
        let files = sent.files.iter().map(|sent| &sent.file).collect();
        ctx.printer.show(&Added { files }, || {
            let lines = sent.files.iter().map(|sent| {
                let file = file_text(&sent.file);
                if sent.existing {
                    format!(
                        "#{item} has {file}; it was attached once, by this command or by the same one before."
                    )
                } else {
                    format!("Attached {file} to #{item}.")
                }
            });
            lines.collect::<Vec<_>>().join("\n")
        });
    }
    match sent.failure {
        Some(failure) if sent.files.is_empty() => Err(failure),
        Some(failure) => Err(failure.after_answer()),
        None => Ok(()),
    }
}

/// Shows every file of an item and of the notes on it, also those an item's own answer has no room
/// for.
async fn list(args: FileListArgs, ctx: &Context) -> Result<(), Failure> {
    let connection = ctx.connect().await?;
    let item = connection.resolve(&args.key).await?;
    let listed = connection.client.files(item).await;
    let listed = listed.map_err(|error| connection.failed(error))?;
    ctx.printer.show(&listed, || {
        if listed.files.is_empty() {
            return format!("#{item} has no files.");
        }
        let lines = listed.files.iter().map(|file| {
            let place = file.note.map(|note| format!(" on note {note}"));
            let place = place.unwrap_or_default();
            format!("Attached by {}{place}: {}", file.by, file_text(file))
        });
        lines.collect::<Vec<_>>().join("\n")
    });
    Ok(())
}

/// The note files are sent for, before it is written.
pub struct NoteToCome<'a> {
    /// What it will say.
    pub text: &'a str,
    /// Whether it is meant for the item's issue too.
    pub publish: bool,
}

impl NoteToCome<'_> {
    /// The key it goes under with the files at `paths`: the same words and the same files on the same
    /// item, the same key.
    ///
    /// # Errors
    /// A [`Failure`] for a file that cannot be read.
    fn key(
        &self,
        item: ItemId,
        paths: &[PathBuf],
        names: &[FileName],
    ) -> Result<SendingKey, Failure> {
        let files: Result<Vec<_>, Failure> = (paths.iter().zip(names))
            .map(|(path, name)| {
                let content = fs::read(path).map_err(|error| unreadable(path, &error))?;
                Ok(key_of(&[name.as_str().as_bytes(), &content]))
            })
            .collect();
        let files = files?;
        let item = item.get().to_be_bytes();
        let publish: &[u8] = if self.publish { b"published" } else { b"" };
        let mut parts: Vec<&[u8]> = vec![b"note", &item, self.text.as_bytes(), publish];
        parts.extend(files.iter().map(|file| file.as_str().as_bytes()));
        Ok(key_of(&parts))
    }
}

/// A file the server took.
pub struct SentFile {
    /// The file.
    pub file: ItemFile,
    /// Whether an earlier sending of the same thing stored it.
    pub existing: bool,
    key: SendingKey,
}

/// What came of sending several files.
pub struct Sent {
    /// Those the server took, in the order they were given, each once.
    pub files: Vec<SentFile>,
    /// Why it did not take the one after them, when it did not.
    pub failure: Option<Failure>,
    /// The key their note goes under; none for a note without files, which may be meant to say the
    /// same thing twice.
    pub note: Option<SendingKey>,
}

/// The key of a sending of these parts: the same parts, the same key.
pub fn key_of(parts: &[&[u8]]) -> SendingKey {
    let mut hash = Sha256::new();
    for part in parts {
        // Its length keeps a part from running into the next one.
        let length = u64::try_from(part.len()).unwrap_or(u64::MAX);
        hash.update(length.to_be_bytes());
        hash.update(part);
    }
    SendingKey::from_bytes(hash.finalize().into())
}

/// Sends the files at `paths` to an item, each once and in their order, up to the first one that is
/// refused. Those sent for a note wait for it on the server; [`take_back`] removes the ones no note
/// came for.
///
/// # Errors
/// A [`Failure`] for a path that names no file the server could take, and for a note also for more
/// files than it may show and for one that cannot be read, before anything is sent.
pub async fn send(
    connection: &Connection,
    item: ItemId,
    paths: &[PathBuf],
    note: Option<&NoteToCome<'_>>,
) -> Result<Sent, Failure> {
    if note.is_some() && paths.len() > AttachedFile::MOST_ON_NOTE {
        let says = sentence(&FileRefused::TooManyOnNote.to_string());
        return Err(Failure::refused("too_many_files", says));
    }
    let named: Result<Vec<_>, _> = paths.iter().map(|path| sendable(path)).collect();
    let named = named?;
    let mut sent = Sent {
        files: Vec::with_capacity(named.len()),
        failure: None,
        note: None,
    };
    if named.is_empty() {
        return Ok(sent);
    }
    if let Some(note) = note {
        sent.note = Some(note.key(item, paths, &named)?);
    }
    let client = transfers(connection)?;
    for (path, name) in paths.iter().zip(named) {
        match send_one(&client, item, path, name, sent.note.as_ref()).await {
            Ok(one) if sent.files.iter().any(|sent| sent.key == one.key) => {}
            Ok(one) => sent.files.push(one),
            Err(failure) => {
                sent.failure = Some(failure);
                break;
            }
        }
    }
    Ok(sent)
}

/// Sends one file, for the note of this key when there is one. The key of the note is in its own, so
/// that it is found again by the same command alone: a file that stands on a note serves no other.
async fn send_one(
    client: &Client,
    item: ItemId,
    path: &Path,
    name: FileName,
    note: Option<&SendingKey>,
) -> Result<SentFile, Failure> {
    let content = fs::read(path).map_err(|error| unreadable(path, &error))?;
    let number = item.get().to_be_bytes();
    let mut parts: Vec<&[u8]> = vec![b"file", &number, name.as_str().as_bytes(), &content];
    if let Some(note) = note {
        parts.push(note.as_str().as_bytes());
    }
    let key = key_of(&parts);
    let file = NewFile {
        name,
        key: key.clone(),
        draft: note.is_some(),
    };
    let attached = client.attach_file(item, &file, content).await;
    let attached = attached.map_err(|error| not_taken(path, error))?;
    Ok(SentFile {
        file: attached.file,
        existing: attached.existing,
        key,
    })
}

/// Takes back the files sent for a note that was not written. One a note shows stays on it, and one
/// that cannot be taken back now is removed by the server a day or two later.
pub async fn take_back<'a>(
    connection: &Connection,
    item: ItemId,
    files: impl IntoIterator<Item = &'a SentFile>,
) {
    for sent in files {
        let file = sent.file.id;
        if let Err(error) = connection.client.take_back_draft(item, file).await {
            tracing::debug!(%error, %file, "a file sent for a note could not be taken back");
            return;
        }
    }
}

/// Why the server did not take the file at `path`, whose path the sentence begins with.
pub fn not_taken(path: &Path, error: ClientError) -> Failure {
    let mut failure = Failure::from(error);
    failure.message = format!("{}: {}", path.display(), failure.message);
    failure
}

/// The name a file goes under, once its path is seen to name one the server could take.
///
/// # Errors
/// A [`Failure`] for a path that names no file, one that is too large and one whose name cannot be
/// kept.
pub fn sendable(path: &Path) -> Result<FileName, Failure> {
    let about = fs::metadata(path).map_err(|error| unreadable(path, &error))?;
    let shown = path.display();
    if !about.is_file() {
        return Err(Failure::config(
            "not_a_file",
            format!("{shown} is not a file; name the files themselves."),
        ));
    }
    if about.len() > AttachedFile::MOST_BYTES {
        return Err(Failure::refused(
            "file_too_large",
            format!(
                "{shown} is {}; a file is at most {}.",
                FileSize(about.len()),
                FileSize(AttachedFile::MOST_BYTES)
            ),
        ));
    }
    let name = path.file_name().and_then(|name| name.to_str());
    (name.and_then(|name| FileName::parse(name).ok())).ok_or_else(|| {
        Failure::config(
            "invalid_file_name",
            format!(
                "The name of {shown} cannot be kept: it is longer than {} bytes or holds \
                 characters that are not shown. Rename a copy of it.",
                FileName::LONGEST
            ),
        )
    })
}

/// The failure of reading the file at `path`.
pub fn unreadable(path: &Path, error: &io::Error) -> Failure {
    let message = format!("{} cannot be read: {error}.", path.display());
    Failure::config("unreadable_file", message)
}

/// The client files go and come through.
///
/// # Errors
/// A [`Failure`] when it cannot be made.
pub fn transfers(connection: &Connection) -> Result<Client, Failure> {
    let client = connection.client.separate(ClientOptions::for_files());
    client.map_err(Failure::from)
}

/// Where a file was written.
#[derive(Serialize)]
struct Written {
    file: ItemFile,
    path: PathBuf,
}

/// Writes what a file of an item holds to a path nothing is at.
async fn get(args: FileGetArgs, ctx: &Context) -> Result<(), Failure> {
    let connection = ctx.connect().await?;
    let item = connection.resolve(&args.key).await?;
    let listed = connection.client.files(item).await;
    let listed = listed.map_err(|error| connection.failed(error))?;
    let Some(file) = (listed.files.into_iter()).find(|file| file.id == args.file) else {
        let message = format!(
            "#{item} has no file {}; yw file list {item} shows the ones it has.",
            args.file
        );
        return Err(Failure::refused("not_found", message));
    };
    let content = transfers(&connection)?.file_content(item, &file).await?;
    let path = if args.to.is_dir() {
        args.to.join(local_name(&file.name))
    } else {
        args.to
    };
    write_new(&path, &content)?;
    let written = Written { file, path };
    ctx.printer.show(&written, || {
        let Written { file, path } = &written;
        format!("Wrote {} to {}.", file_text(file), path.display())
    });
    Ok(())
}

/// What a file is called on this machine. The system one name is meant for another place on another:
/// Windows reads `C:notes.txt` as a path on drive C, `notes.txt:x` as a part of `notes.txt` and
/// `aux.log` as a device, and drops a dot at the end. So every machine gets the name that means the
/// same on all of them.
fn local_name(name: &FileName) -> String {
    let mut local: String = (name.as_str().chars())
        .map(|c| {
            if matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*') {
                '_'
            } else {
                c
            }
        })
        .collect();
    if local.ends_with(['.', ' ']) {
        local.push('_');
    }
    if names_a_device(&local) {
        local.insert(0, '_');
    }
    local
}

/// Writes a file that is not there yet, whole or not at all.
///
/// # Errors
/// A [`Failure`] when something is there, and when it cannot be written.
pub fn write_new(path: &Path, content: &[u8]) -> Result<(), Failure> {
    let shown = path.display();
    let mut file = fs::File::create_new(path).map_err(|error| {
        if error.kind() != io::ErrorKind::AlreadyExists {
            return unwritable(path, &error);
        }
        Failure::config(
            "file_exists",
            format!("{shown} is there already and stays as it is; name another path with --to."),
        )
    })?;
    file.write_all(content).map_err(|error| {
        if let Err(left) = fs::remove_file(path) {
            tracing::debug!(error = %left, "a file written in part could not be removed");
        }
        unwritable(path, &error)
    })
}

fn unwritable(path: &Path, error: &io::Error) -> Failure {
    let message = format!("{} cannot be written: {error}.", path.display());
    Failure::config("unwritable_file", message)
}

/// Removes a file of an item.
async fn remove(args: FileRemoveArgs, ctx: &Context) -> Result<(), Failure> {
    let connection = ctx.connect().await?;
    let item = connection.resolve(&args.key).await?;
    let file = args.file;
    let answer = connection.client.remove_file(item, file).await;
    let answer = answer.map_err(|error| connection.failed(error))?;
    ctx.printer.show(&answer, || {
        if answer.removed {
            format!("Removed file {file} from #{item}.")
        } else {
            format!("Nothing changed: #{item} has no file {file}.")
        }
    });
    Ok(())
}

/// A file with its number, which `yw file get` and `yw file remove` name it by.
pub fn file_text(file: &ItemFile) -> String {
    format!("file {}, {} ({})", file.id, file.name, FileSize(file.size))
}
