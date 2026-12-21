//! An out-of-tree verifier receives typed publication facts on stdin. Only matching,
//! authoritative evidence from a bounded response can become an issue label request.

use std::io::{self, Read, Write};
use std::net::Shutdown;
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use nix::sys::signal::{Signal, killpg};
use nix::unistd::Pid;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use yw_domain::commit::CommitSha;
use yw_domain::ids::ItemId;
use yw_domain::review::PrRef;
use yw_domain::tracker::{IssueNumber, LabelEvent, LabelEventRef, LabelRun, TrackerRepo};

use crate::supervise::{Ended, NEVER, follow};

const RESPONSE_LIMIT: usize = 8192;
const POLL: Duration = Duration::from_millis(50);

/// The immutable run and issue facts supplied to a verifier.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LabelFacts {
    /// The work item carrying the issue reference.
    pub item: ItemId,
    /// The issue's repository.
    pub repo: TrackerRepo,
    /// The issue's number in its repository.
    pub number: IssueNumber,
    /// The recorded pull request.
    pub pr: PrRef,
    /// The full source commit that passed the checks.
    pub checked_sha: CommitSha,
    /// The run the proof covers.
    pub run: LabelRun,
    /// The event being verified.
    pub event: LabelEvent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Proof {
    ReleaseInclusion,
    FactoryClosure,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Verified {
    facts: LabelFacts,
    event_ref: LabelEventRef,
    proof: Proof,
}

/// Why a verifier could not supply evidence for the label.
#[derive(Debug, Error)]
pub enum VerificationError {
    /// The verifier could not be started or followed.
    #[error("the issue label verifier could not be run")]
    NotRun,
    /// The verifier returned failure or found no proof.
    #[error("the issue label verifier found no confirmed event")]
    Unconfirmed,
    /// The verifier used its allotted time.
    #[error("the issue label verifier timed out")]
    TimedOut,
    /// The verifier exceeded the output limit.
    #[error("the issue label verifier reply exceeded its size limit")]
    TooLong,
    /// A required proof field was missing or malformed.
    #[error("the issue label verifier reply is malformed")]
    Malformed,
    /// The reply describes another item, pull request, commit, run or event.
    #[error("the issue label verifier reply does not match the recorded facts")]
    Unmatched,
    /// The reply verifies the wrong condition.
    #[error("the issue label verifier reply does not establish the requested event")]
    WrongProof,
}

/// Reads a verified event reference from a bounded response that proves the requested facts.
///
/// # Errors
/// [`VerificationError`] for oversized, malformed or mismatched proof.
pub fn verify_label_proof(
    expected: &LabelFacts,
    reply: &[u8],
) -> Result<LabelEventRef, VerificationError> {
    if reply.len() > RESPONSE_LIMIT {
        return Err(VerificationError::TooLong);
    }
    let verified: Verified =
        serde_json::from_slice(reply).map_err(|_| VerificationError::Malformed)?;
    if verified.facts != *expected {
        return Err(VerificationError::Unmatched);
    }
    if !matches!(
        (expected.event, verified.proof),
        (LabelEvent::Delivered, Proof::ReleaseInclusion)
            | (LabelEvent::Closed, Proof::FactoryClosure)
    ) {
        return Err(VerificationError::WrongProof);
    }
    Ok(verified.event_ref)
}

/// Runs a verifier whose caller checked the executable's path and identity. The executable's
/// directory is the working directory. Arguments, inherited credentials and diagnostics are
/// excluded from the protocol.
///
/// # Errors
/// [`VerificationError`] when execution or proof fails.
pub fn run_label_verifier(
    program: &Path,
    facts: &LabelFacts,
    time: Duration,
) -> Result<LabelEventRef, VerificationError> {
    let deadline = Instant::now() + time;
    let input = serde_json::to_vec(facts).map_err(|_| VerificationError::Malformed)?;
    let (mut send, stdin) = UnixStream::pair().map_err(|_| VerificationError::NotRun)?;
    send.write_all(&input)
        .map_err(|_| VerificationError::NotRun)?;
    send.shutdown(Shutdown::Write)
        .map_err(|_| VerificationError::NotRun)?;
    let (stdout, reply) = UnixStream::pair().map_err(|_| VerificationError::NotRun)?;
    let cwd = program.parent().ok_or(VerificationError::NotRun)?;
    let mut child = Command::new(program)
        .process_group(0)
        .current_dir(cwd)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .stdin(Stdio::from(OwnedFd::from(stdin)))
        .stdout(Stdio::from(OwnedFd::from(reply)))
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| VerificationError::NotRun)?;
    let group = i32::try_from(child.id())
        .map(Pid::from_raw)
        .map_err(|_| VerificationError::NotRun)?;
    let captured = std::thread::scope(|scope| {
        let reader = scope.spawn(move || capture(stdout, deadline));
        let ended = follow(
            &mut child,
            deadline.saturating_duration_since(Instant::now()),
            Duration::ZERO,
            &NEVER,
        )
        .map_err(|_| VerificationError::NotRun);
        let _ = killpg(group, Signal::SIGKILL);
        let capture = reader.join().map_err(|_| VerificationError::NotRun)?;
        match ended? {
            Ended::Exited(status) if status.success() => capture,
            Ended::Exited(_) if matches!(capture, Err(VerificationError::TooLong)) => capture,
            Ended::Exited(_) => Err(VerificationError::Unconfirmed),
            Ended::OutOfTime | Ended::Stopped => Err(VerificationError::TimedOut),
        }
    })?;
    verify_label_proof(facts, &captured)
}

fn capture(mut output: UnixStream, deadline: Instant) -> Result<Vec<u8>, VerificationError> {
    let mut reply = Vec::new();
    let mut bytes = [0; 1024];
    loop {
        let time = deadline.saturating_duration_since(Instant::now());
        if time.is_zero() {
            return Err(VerificationError::TimedOut);
        }
        output
            .set_read_timeout(Some(time.min(POLL)))
            .map_err(|_| VerificationError::NotRun)?;
        match output.read(&mut bytes) {
            Ok(0) => return Ok(reply),
            Ok(count) if reply.len() + count <= RESPONSE_LIMIT => {
                reply.extend_from_slice(&bytes[..count])
            }
            Ok(_) => return Err(VerificationError::TooLong),
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock
                        | io::ErrorKind::TimedOut
                        | io::ErrorKind::Interrupted
                ) => {}
            Err(_) => return Err(VerificationError::NotRun),
        }
    }
}
