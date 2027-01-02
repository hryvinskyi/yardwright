//! The documents of a project, as clap reads them.

use std::path::PathBuf;

use clap::{Args, Subcommand, ValueEnum};

use yw_client::api::DocumentName;
use yw_domain::document::{DocumentPath, DocumentRole};
use yw_domain::ids::{ConflictId, DocumentId, VersionId};

use super::notes::parse_number;

/// `yw kb`.
#[derive(Debug, Subcommand)]
pub enum KbCommand {
    /// Show the documents, each with its latest version.
    List(KbListArgs),
    /// Find notes by the words of a question, by what it means and by names.
    Search(KbSearchArgs),
    /// Show what is around a document: what links to it, where its links lead, and what says something close.
    Related(KbRelatedArgs),
    /// Show what a document holds, or write it to this machine.
    Get(KbGetArgs),
    /// Write a whole document, a new one or over a version that you read.
    Put(KbPutArgs),
    /// Change one paragraph of a note, or add to it.
    Edit(KbEditArgs),
    /// Show the versions of a document, the latest first.
    History(KbHistoryArgs),
    /// Move a document. The links to it in other notes follow.
    Move(KbMoveArgs),
    /// Remove a document. Its history stays.
    Remove(KbRemoveArgs),
    /// Bring back a removed document, or what a document held in an earlier version.
    Restore(KbRestoreArgs),
    /// Show what was not put into the documents, as somebody else had changed the same place.
    Conflicts(KbConflictsArgs),
    /// Settle a conflict: put its edition into the document, or leave the document as it is.
    Settle(KbSettleArgs),
    /// Erase for good what earlier versions of a document held. For an admin.
    Erase(KbEraseArgs),
}

/// A document: where it lies, or `id:` and its number. No path has a colon.
fn parse_document(text: &str) -> Result<DocumentName, String> {
    match text.strip_prefix("id:") {
        Some(number) => Ok(DocumentName::Id(DocumentId(parse_number(
            number, "document",
        )?))),
        None => parse_path(text).map(DocumentName::Path),
    }
}

fn parse_path(text: &str) -> Result<DocumentPath, String> {
    DocumentPath::parse(text).map_err(|error| error.to_string())
}

fn parse_version(text: &str) -> Result<VersionId, String> {
    parse_number(text, "version").map(VersionId)
}

fn parse_conflict(text: &str) -> Result<ConflictId, String> {
    parse_number(text, "conflict").map(ConflictId)
}

/// `yw kb list`.
#[derive(Debug, Args)]
pub struct KbListArgs {
    /// Only the documents in this folder.
    #[arg(value_parser = parse_path)]
    pub folder: Option<DocumentPath>,
    /// Those that are removed, instead of those that are there.
    #[arg(long)]
    pub removed: bool,
}

/// `yw kb search`.
#[derive(Debug, Args)]
pub struct KbSearchArgs {
    /// The question, or its words.
    pub question: String,
    /// Another way to ask the same, such as in the language of the notes. It can be given several times.
    #[arg(long, value_name = "QUESTION")]
    pub also: Vec<String>,
    /// Only notes that are this to the project.
    #[arg(long, value_enum)]
    pub role: Option<RoleArg>,
    /// Only the notes in this folder.
    #[arg(long = "in", value_name = "FOLDER", value_parser = parse_path)]
    pub folder: Option<DocumentPath>,
    /// How many notes to show, 1 to 50; 10 when absent.
    #[arg(long)]
    pub limit: Option<u32>,
}

/// What a document is to the project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum RoleArg {
    /// It says how things are now.
    Living,
    /// It says what was decided and why.
    Decision,
    /// It says what was done once.
    Journal,
}

impl From<RoleArg> for DocumentRole {
    fn from(role: RoleArg) -> Self {
        match role {
            RoleArg::Living => Self::Living,
            RoleArg::Decision => Self::Decision,
            RoleArg::Journal => Self::Journal,
        }
    }
}

/// `yw kb related`.
#[derive(Debug, Args)]
pub struct KbRelatedArgs {
    /// The document: its path, or `id:` and its number.
    #[arg(value_parser = parse_document)]
    pub document: DocumentName,
}

/// `yw kb get`.
#[derive(Debug, Args)]
pub struct KbGetArgs {
    /// The document: its path, or `id:` and its number.
    #[arg(value_parser = parse_document)]
    pub document: DocumentName,
    /// The version to show; the latest when absent.
    #[arg(long, value_parser = parse_version)]
    pub version: Option<VersionId>,
    /// Show the paragraphs of a note apart, each with the fingerprint that `yw kb edit` names it by.
    #[arg(long, conflicts_with_all = ["version", "to"])]
    pub paragraphs: bool,
    /// Write it here byte by byte: a path nothing is at yet, or a folder, where it keeps its name.
    #[arg(long, value_name = "PATH")]
    pub to: Option<PathBuf>,
}

/// `yw kb put`.
#[derive(Debug, Args)]
pub struct KbPutArgs {
    /// The document: its path, or `id:` and its number.
    #[arg(value_parser = parse_document)]
    pub document: DocumentName,
    /// The file that has the content; standard input when absent.
    #[arg(long, value_name = "PATH")]
    pub file: Option<PathBuf>,
    /// The version that the content was made from; leave it out for a new document.
    #[arg(long, value_name = "VERSION", value_parser = parse_version)]
    pub from: Option<VersionId>,
    /// Let most of the text go.
    #[arg(long)]
    pub accept_loss: bool,
}

/// `yw kb edit`.
#[derive(Debug, Args)]
#[command(group = clap::ArgGroup::new("what").required(true))]
pub struct KbEditArgs {
    /// The note: its path, or `id:` and its number.
    #[arg(value_parser = parse_document)]
    pub document: DocumentName,
    /// Put the text in place of the paragraph with this fingerprint.
    #[arg(long, group = "what", value_name = "FINGERPRINT")]
    pub replace: Option<String>,
    /// Put the text below the paragraph with this fingerprint.
    #[arg(long, group = "what", value_name = "FINGERPRINT")]
    pub after: Option<String>,
    /// Take out the paragraph with this fingerprint.
    #[arg(
        long,
        group = "what",
        value_name = "FINGERPRINT",
        conflicts_with = "text"
    )]
    pub remove: Option<String>,
    /// Put the text at the end of what stands right under the heading that `--heading` names; without one, at
    /// the end of what stands above the first heading.
    #[arg(long, group = "what", conflicts_with = "nth")]
    pub under: bool,
    /// A heading above the place; give it again for each one, from the outer to the inner.
    #[arg(long, value_name = "TITLE")]
    pub heading: Vec<String>,
    /// Which paragraph it is of several that say the same under the same headings, the first being 0.
    #[arg(long)]
    pub nth: Option<usize>,
    /// The text; standard input when absent.
    #[arg(long)]
    pub text: Option<String>,
}

/// `yw kb history`.
#[derive(Debug, Args)]
pub struct KbHistoryArgs {
    /// The document: its path, or `id:` and its number.
    #[arg(value_parser = parse_document)]
    pub document: DocumentName,
    /// Those before this version.
    #[arg(long, value_name = "VERSION", value_parser = parse_version)]
    pub before: Option<VersionId>,
    /// How many, 1 to 100.
    #[arg(long, default_value_t = 20)]
    pub limit: u32,
}

/// `yw kb move`.
#[derive(Debug, Args)]
pub struct KbMoveArgs {
    /// The document: its path, or `id:` and its number.
    #[arg(value_parser = parse_document)]
    pub document: DocumentName,
    /// Where it is to lie.
    #[arg(value_parser = parse_path)]
    pub to: DocumentPath,
    /// The version that you saw; the latest when absent.
    #[arg(long, value_name = "VERSION", value_parser = parse_version)]
    pub from: Option<VersionId>,
}

/// `yw kb remove`.
#[derive(Debug, Args)]
pub struct KbRemoveArgs {
    /// The document: its path, or `id:` and its number.
    #[arg(value_parser = parse_document)]
    pub document: DocumentName,
    /// The version that you saw; the latest when absent.
    #[arg(long, value_name = "VERSION", value_parser = parse_version)]
    pub from: Option<VersionId>,
}

/// `yw kb restore`.
#[derive(Debug, Args)]
pub struct KbRestoreArgs {
    /// The document: its path, or `id:` and its number.
    #[arg(value_parser = parse_document)]
    pub document: DocumentName,
    /// The latest version, as you saw it; the one of now when absent.
    #[arg(long, value_name = "VERSION", value_parser = parse_version)]
    pub from: Option<VersionId>,
    /// The version whose content it is to get; what it held last when absent.
    #[arg(long, value_parser = parse_version)]
    pub version: Option<VersionId>,
    /// Where a removed document is to lie; where it lay last when absent.
    #[arg(long, value_name = "PATH", value_parser = parse_path)]
    pub to: Option<DocumentPath>,
}

/// `yw kb conflicts`.
#[derive(Debug, Args)]
pub struct KbConflictsArgs {
    /// Only those of this document: its path, or `id:` and its number.
    #[arg(value_parser = parse_document)]
    pub document: Option<DocumentName>,
    /// The settled ones too.
    #[arg(long)]
    pub settled: bool,
    /// Those after this one.
    #[arg(long, value_name = "CONFLICT", value_parser = parse_conflict)]
    pub after: Option<ConflictId>,
    /// Write the edition of this conflict to `--to` instead.
    #[arg(
        long,
        value_name = "CONFLICT",
        value_parser = parse_conflict,
        requires = "to",
        conflicts_with_all = ["document", "settled", "after"]
    )]
    pub save: Option<ConflictId>,
    /// Where to write it: a path nothing is at yet.
    #[arg(long, value_name = "PATH", requires = "save")]
    pub to: Option<PathBuf>,
}

/// `yw kb settle`.
#[derive(Debug, Args)]
#[command(group = clap::ArgGroup::new("end").required(true))]
pub struct KbSettleArgs {
    /// The conflict, as `yw kb conflicts` shows it.
    #[arg(value_parser = parse_conflict)]
    pub conflict: ConflictId,
    /// Put its edition into the document, in place of the one that stands there.
    #[arg(long, group = "end")]
    pub take: bool,
    /// Leave the document as it is.
    #[arg(long, group = "end")]
    pub drop: bool,
}

/// `yw kb erase`.
#[derive(Debug, Args)]
pub struct KbEraseArgs {
    /// The document: its path, or `id:` and its number.
    #[arg(value_parser = parse_document)]
    pub document: DocumentName,
    /// The versions, as `yw kb history` shows them; not the latest one.
    #[arg(required_unless_present = "begin_anew", value_name = "VERSION", value_parser = parse_version)]
    pub versions: Vec<VersionId>,
    /// Erase no version. Have only what the open editors of the note share begun anew, for a note that nobody can
    /// open or write because that is damaged.
    #[arg(long, conflicts_with = "versions")]
    pub begin_anew: bool,
    /// Go ahead without asking.
    #[arg(long)]
    pub yes: bool,
}
