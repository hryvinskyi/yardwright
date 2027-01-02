//! The notes and the files of an item, as clap reads them.

use std::path::PathBuf;

use clap::{Args, Subcommand};

use yw_domain::ids::{FileId, NoteId};
use yw_domain::item::{ItemKey, Reaction};

/// `yw note`.
#[derive(Debug, Args)]
pub struct NoteArgs {
    /// The item: its local id or its reference.
    #[arg(value_parser = ItemKey::parse)]
    pub key: ItemKey,
    /// What the note says.
    #[arg(required_unless_present = "delete")]
    pub text: Option<String>,
    /// Mean it for the item's issue in the tracker too.
    #[arg(long, conflicts_with_all = ["edit", "delete"])]
    pub publish: bool,
    /// Make this note of yours say the text instead: its number, as `yw item` shows it.
    #[arg(long, value_name = "NOTE", value_parser = parse_note)]
    pub edit: Option<NoteId>,
    /// Delete this note of yours and the reactions to it: its number, as `yw item` shows it.
    #[arg(long, value_name = "NOTE", value_parser = parse_note, conflicts_with_all = ["edit", "text"])]
    pub delete: Option<NoteId>,
    /// Attach this file to the note; give it again for each file.
    #[arg(long, value_name = "PATH", conflicts_with_all = ["edit", "delete"])]
    pub attach: Vec<PathBuf>,
}

fn parse_note(text: &str) -> Result<NoteId, String> {
    parse_number(text, "note").map(NoteId)
}

fn parse_file(text: &str) -> Result<FileId, String> {
    parse_number(text, "file").map(FileId)
}

/// The number of a `what`, as `yw item` shows it.
pub(super) fn parse_number(text: &str, what: &str) -> Result<u64, String> {
    text.parse::<u64>()
        .ok()
        .filter(|number| *number > 0)
        .ok_or_else(|| format!("'{text}' is not a {what}'s number; numbers are whole"))
}

/// `yw file`.
#[derive(Debug, Subcommand)]
pub enum FileCommand {
    /// Attach files to a work item.
    Add(FileAddArgs),
    /// Show every file of a work item and of the notes on it, each with its number.
    List(FileListArgs),
    /// Write what a file of a work item holds to this machine; a file there already stays as it is.
    Get(FileGetArgs),
    /// Remove a file you attached to a work item; an admin removes any.
    Remove(FileRemoveArgs),
}

/// `yw file add`.
#[derive(Debug, Args)]
pub struct FileAddArgs {
    /// The item: its local id or its reference.
    #[arg(value_parser = ItemKey::parse)]
    pub key: ItemKey,
    /// The files, each at most 10 MB.
    #[arg(required = true, value_name = "PATH")]
    pub paths: Vec<PathBuf>,
}

/// `yw file list`.
#[derive(Debug, Args)]
pub struct FileListArgs {
    /// The item: its local id or its reference.
    #[arg(value_parser = ItemKey::parse)]
    pub key: ItemKey,
}

/// `yw file get`.
#[derive(Debug, Args)]
pub struct FileGetArgs {
    /// The item: its local id or its reference.
    #[arg(value_parser = ItemKey::parse)]
    pub key: ItemKey,
    /// The file's number, as `yw file list` shows it.
    #[arg(value_parser = parse_file)]
    pub file: FileId,
    /// Where to write it: a path nothing is at yet, or a folder, where it keeps its name.
    #[arg(long, value_name = "PATH")]
    pub to: PathBuf,
}

/// `yw file remove`.
#[derive(Debug, Args)]
pub struct FileRemoveArgs {
    /// The item: its local id or its reference.
    #[arg(value_parser = ItemKey::parse)]
    pub key: ItemKey,
    /// The file's number, as `yw file list` shows it.
    #[arg(value_parser = parse_file)]
    pub file: FileId,
}

/// `yw react`.
#[derive(Debug, Args)]
pub struct ReactArgs {
    /// The item: its local id or its reference.
    #[arg(value_parser = ItemKey::parse)]
    pub key: ItemKey,
    /// The note's number, as `yw item` shows it.
    #[arg(value_parser = parse_note)]
    pub note: NoteId,
    /// The reaction: `agree`, `done`, `looking` or `thanks`.
    #[arg(value_parser = Reaction::parse)]
    pub reaction: Reaction,
    /// Take the reaction back instead.
    #[arg(long)]
    pub undo: bool,
}

/// `yw news`.
#[derive(Debug, Args)]
pub struct NewsArgs {
    /// What you have read too.
    #[arg(long)]
    pub all: bool,
    /// Mark what is shown as read, once it is shown.
    #[arg(long)]
    pub read: bool,
}
