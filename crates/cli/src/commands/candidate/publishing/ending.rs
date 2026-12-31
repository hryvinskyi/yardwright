//! What a person is told when a run of a publication ends.

use yw_candidate::{Doubt, End, Fault, Publication};
use yw_client::api::CandidateProposal;

use crate::failure::{Failure, sentence};

/// How much of a commit's name a person is shown.
const SHORT: usize = 12;

/// Whether the version of the `proposal` works, and that is recorded.
///
/// # Errors
/// A [`Failure`] that says what is known instead, and what to do next.
pub(super) fn ended(
    publication: Publication<Failure>,
    proposal: &CandidateProposal,
) -> Result<(), Failure> {
    let id = proposal.candidate.short();
    let recipient = &proposal.recipient;
    let unknown = |code: &str, message: String| Err(Failure::unreachable(code, message));
    match publication {
        Publication::Ended(End::Live { .. }) => Ok(()),
        Publication::Ended(end @ End::Failed(_)) => Err(Failure::refused(
            "publication_failed",
            format!(
                "{} Its proposal is closed; what worked there before: yw candidate proposal {id}",
                how(&end, proposal)
            ),
        )),
        Publication::Ended(end @ End::Refused { .. }) => Err(Failure::refused(
            "publication_refused",
            format!("{} It stays approved.", how(&end, proposal)),
        )),
        Publication::Unrecorded { end, error } => unknown(
            "outcome_not_recorded",
            format!(
                "{} The server did not record that: {} Give the same command again; it looks first, and nothing \
                 is done twice.",
                how(&end, proposal),
                error.message
            ),
        ),
        Publication::Outdated { what } => Err(Failure::refused(
            "candidate_outdated",
            format!(
                "Candidate {id} is not what the project would let out now, so it is not published:{}\nCheck the \
                 changes again and propose what they make: yw candidate check {}",
                lines(&what),
                proposal.name
            ),
        )),
        Publication::NotCompared { why } => unknown(
            "candidate_not_compared",
            format!(
                "Whether candidate {id} is still what the project would let out is not known, so it is not \
                 published. {}",
                sentence(&why)
            ),
        ),
        Publication::NotKnown(doubt) => unknown(
            "publication_not_known",
            format!(
                "Whether candidate {id} reached {recipient} is not known. {} The same command looks again first.",
                left_open(&doubt)
            ),
        ),
        Publication::NotLive {
            reference,
            is_recorded,
        } => {
            let more = if is_recorded {
                ""
            } else {
                " The server could not be told of that."
            };
            unknown(
                "not_live_yet",
                format!(
                    "The request to publish candidate {id} was accepted as {reference}, and its version does \
                     not work yet.{more} The same command goes on waiting."
                ),
            )
        }
        Publication::Stopped => unknown(
            "stopped",
            format!(
                "Stopped. The same command goes on with the publication; how far it is: yw candidate proposal {id}"
            ),
        ),
        Publication::Denied(failure) | Publication::NoAnswer(failure) => Err(failure),
    }
}

/// How the publication ended, by what the program says.
fn how(end: &End, proposal: &CandidateProposal) -> String {
    let id = proposal.candidate.short();
    let recipient = &proposal.recipient;
    match end {
        End::Live { version, .. } => {
            format!("Candidate {id} works at {recipient} as {version}.")
        }
        End::Failed(Fault::Said { reason }) => format!(
            "The publication of candidate {id} failed: {}",
            sentence(reason)
        ),
        End::Failed(Fault::OtherCommit { version, commit }) => {
            let commit = commit.as_str();
            format!(
                "The publication of candidate {id} failed: {version} works at {recipient}, and that is another \
                 commit, {}.",
                commit.get(..SHORT).unwrap_or(commit)
            )
        }
        End::Refused { reason } => format!(
            "The program refused to publish candidate {id}, and nothing was done: {}",
            sentence(reason)
        ),
    }
}

/// What the program said last of a publication that nobody can tell the end of.
fn left_open(doubt: &Doubt) -> String {
    match doubt {
        Doubt::NoAnswer { why } => sentence(why),
        Doubt::Absent => {
            "It was asked for, and the program that publishes sees nothing of it.".to_owned()
        }
        Doubt::Begun { reason } => format!("It was begun and not finished: {}", sentence(reason)),
    }
}

/// Each of the texts on a line of its own.
fn lines(texts: &[String]) -> String {
    texts.iter().map(|text| format!("\n  {text}")).collect()
}

#[cfg(test)]
#[path = "ending_tests.rs"]
mod tests;
