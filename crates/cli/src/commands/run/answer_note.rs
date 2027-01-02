//! The note that puts an answer of a run on its item, for the person who approves it or ends with it.

use sha2::{Digest as _, Sha256};

use yw_client::api::{NewFile, NoteRequest};
use yw_client::{ClientError, ClientOptions};
use yw_domain::ids::{FileId, ItemId};
use yw_domain::item::{FileName, NoteText, SendingKey};
use yw_run::{RunKey, StepAnswer};

use super::super::journal::Journal;
use super::super::journal::record::Record;
use super::saved::checkpoint;
use crate::context::Connection;
use crate::failure::{Failure, sentence};

/// An answer as it is sent.
#[derive(Debug, PartialEq, Eq)]
struct AnswerNote {
    /// What the note says: which answer it is, and as much of the answer as it holds.
    text: String,
    key: SendingKey,
    /// The whole answer, where the note does not hold it.
    file: Option<AnswerFile>,
}

/// An answer that is too long for a note.
#[derive(Debug, PartialEq, Eq)]
struct AnswerFile {
    name: String,
    key: SendingKey,
    content: String,
    /// What the note says when the server does not take the file.
    refused: String,
}

impl AnswerNote {
    /// The note with `answer` of `run`. The same answer goes under the same keys whenever it is sent.
    fn of(run: &RunKey, answer: &StepAnswer) -> Self {
        let StepAnswer {
            step,
            number,
            text,
            outcome,
            ..
        } = answer;
        let key = |what: &str| {
            let named = format!("{what} {run} {step} {number}");
            SendingKey::from_bytes(Sha256::digest(named).into())
        };
        let comes_to = outcome.as_ref().map_or_else(String::new, |outcome| {
            format!(", which comes to `{outcome}`")
        });
        let heading = format!("Answer of run {run}, step {step}{comes_to}:\n");
        let room = NoteText::LONGEST.saturating_sub(heading.chars().count());
        if text.chars().count() <= room {
            return Self {
                text: heading + text,
                key: key("note"),
                file: None,
            };
        }
        let begun = |rest: String| {
            let room = room.saturating_sub(rest.chars().count());
            format!("{heading}{}{rest}", beginning(text, room))
        };
        let name = format!("answer-{run}.md");
        Self {
            text: begun(format!("\n\nThe rest is in the file {name} of this note.")),
            key: key("note"),
            file: Some(AnswerFile {
                name,
                key: key("file"),
                content: text.clone(),
                refused: begun(format!(
                    "\n\nThe rest is not on the server, which took no file for it. The whole answer is on the machine of the run, in yw's state directory: run.json in the directory {run} under runs/."
                )),
            }),
        }
    }
}

/// As much of `text` as has `room` characters at most and ends where a line or a word does; cut
/// within a word when that is longer than the room.
fn beginning(text: &str, room: usize) -> &str {
    let Some((end, next)) = text.char_indices().nth(room) else {
        return text;
    };
    let cut = text.get(..end).unwrap_or(text);
    if next.is_whitespace() {
        return cut.trim_end();
    }
    cut.rsplit_once(char::is_whitespace)
        .map_or(cut, |(whole_words, _)| whole_words.trim_end())
}

/// Puts the latest answer that a person reads on the item, unless it stands there. Sent again after a
/// reply that was lost, it finds what the server stored: one note, with one file at most. A file that
/// the server does not take keeps nobody from the answer: its note goes without it and says so.
///
/// # Errors
/// The failure to tell the server or to write down that it was told.
pub(super) async fn put_answer(
    connection: &Connection,
    journal: &Journal,
    record: &mut Record,
) -> Result<(), Failure> {
    let Some(answer) = record.unnoted_answer() else {
        return Ok(());
    };
    let number = answer.number;
    let item = record.item();
    let AnswerNote {
        mut text,
        key,
        file,
    } = AnswerNote::of(record.progress.run.key(), answer);
    let mut files = Vec::new();
    if let Some(file) = file {
        match send(connection, item, &file).await? {
            Some(sent) => files.push(sent),
            None => text = file.refused,
        }
    }
    let note = NoteRequest {
        text,
        publish: false,
        files,
        key: Some(key),
    };
    connection
        .client
        .note(item, &note)
        .await
        .map_err(|error| connection.failed(error))?;
    record.noted_answer = Some(number);
    checkpoint(journal, record)
}

/// Sends the file ahead of its note, for which it waits on the server. None when the server does not
/// take it.
///
/// # Errors
/// The failure of a server that may take the file when it is sent again.
async fn send(
    connection: &Connection,
    item: ItemId,
    file: &AnswerFile,
) -> Result<Option<FileId>, Failure> {
    let content = file.content.clone().into_bytes();
    let file = NewFile {
        name: FileName::parse(&file.name)
            .map_err(|error| Failure::config("invalid_file_name", sentence(&error.to_string())))?,
        key: file.key.clone(),
        draft: true,
    };
    let client = connection.client.separate(ClientOptions::for_files())?;
    match client.attach_file(item, &file, content).await {
        Ok(attached) => Ok(Some(attached.file.id)),
        Err(error) if is_file_refused(&error) => {
            tracing::debug!(
                code = error.code(),
                "the server takes no file for an answer"
            );
            Ok(None)
        }
        // How a file fares says nothing of whether the server answers an ordinary request.
        Err(error) => Err(Failure::from(error)),
    }
}

/// Whether the server has no room for a file, so that it would refuse the same one again.
fn is_file_refused(error: &ClientError) -> bool {
    matches!(
        error.code(),
        "files_full" | "too_many_files" | "file_too_large"
    )
}

#[cfg(test)]
#[path = "answer_note_tests.rs"]
mod tests;
