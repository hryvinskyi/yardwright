//! What follows the answer of a run that has nothing to publish: its item goes to a person, who reads
//! the answer and decides what becomes of it.

use yw_client::api::{HoldRecorded, HoldRequest, HoldUntil};
use yw_domain::run::answered_hold_key;

use super::super::journal::Journal;
use super::super::journal::record::Record;
use super::answer_note::put_answer;
use super::saved::checkpoint;
use crate::context::Connection;
use crate::failure::Failure;

/// Puts the answer of a run on its item and holds the item for a person, while the claim is still the
/// run's: without the hold, a claim given back would leave the item to the next agent. What is done
/// is written down at once, so that a repeat goes on from there, and a hold that a person lifted since
/// is not set again.
///
/// # Errors
/// The failure to tell the server or to write down that it was told.
pub(super) async fn hand_over(
    connection: &Connection,
    journal: &Journal,
    record: &mut Record,
) -> Result<(), Failure> {
    put_answer(connection, journal, record).await?;
    hold_for_its_person(connection, journal, record).await
}

/// Holds the item under the key the server knows such a hold by. Sent again after a reply that was
/// lost, it finds the hold the first one made.
async fn hold_for_its_person(
    connection: &Connection,
    journal: &Journal,
    record: &mut Record,
) -> Result<(), Failure> {
    if record.answered_hold.is_some() {
        return Ok(());
    }
    let run = record.progress.run.key();
    let request = HoldRequest {
        until: HoldUntil::NeedsPerson {},
        text: format!(
            "Run {run} answered: read its note. Drop the item if nothing is left to do, or lift this hold to have it worked on."
        ),
        key: Some(answered_hold_key(run)),
    };
    let recorded = connection
        .client
        .hold(record.item(), &request)
        .await
        .map_err(|error| connection.failed(error))?;
    let HoldRecorded::Hold { hold, .. } = recorded else {
        return Err(Failure::refused(
            "answer_handoff_unconfirmed",
            "The run cannot confirm the hold that puts its item before you. Inspect the item before retrying.",
        ));
    };
    record.answered_hold = Some(hold.id);
    checkpoint(journal, record)
}
