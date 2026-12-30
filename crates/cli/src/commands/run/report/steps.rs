//! What the run did, told to the server step by step: as many at once as the connection carries, and
//! few of them only after others had time to go with them.

use std::fmt::Display;
use std::time::{Duration, Instant};

use tokio::sync::watch;

use yw_client::{Client, ClientError};
use yw_domain::run::RunKey;

use super::teller::{Deaf, Told, pause};
use crate::commands::run::journal::Journal;
use crate::commands::run::journal::record::Record;

/// The most steps sent at once.
const STEPS_AT_ONCE: usize = 100;

/// The most of them in bytes, unless one step alone is longer.
const BYTES_AT_ONCE: u64 = 1024 * 1024;

/// How many more bytes go at once after a batch the server took, up to the most. A batch that took
/// too long is halved, so a slow connection comes to carry about as much as it can.
const BYTES_MORE: u64 = 64 * 1024;

/// How long fewer steps than are sent at once wait for others to go with them.
const STEPS_EVERY: Duration = Duration::from_secs(1);

/// How far the server heard what the run did, and how the next steps go to it.
pub(super) struct ToldSteps {
    /// Says when a step was written down.
    steps: watch::Receiver<u64>,
    heard: Heard,
    /// When steps are sent again, however few there are.
    next_steps: Instant,
    /// How many bytes of them go at once.
    bytes_at_once: u64,
}

/// How far the server heard what the run did.
#[derive(Debug, Clone, Copy)]
enum Heard {
    /// It was not asked yet.
    Unknown,
    /// Up to this step.
    Through(u64),
    /// As far as it will: it has as many steps as it keeps of a run, or takes none from here.
    Enough,
}

impl ToldSteps {
    pub(super) fn new(journal: &Journal) -> Self {
        Self {
            steps: journal.steps().written(),
            heard: Heard::Unknown,
            next_steps: Instant::now(),
            bytes_at_once: BYTES_AT_ONCE,
        }
    }

    /// Ends when a step was written down that was not looked at yet; an error when none will be any
    /// more.
    pub(super) async fn changed(&mut self) -> Result<(), watch::error::RecvError> {
        self.steps.changed().await
    }

    /// Sends the next steps the server has not heard.
    pub(super) async fn tell_steps(
        &mut self,
        client: &Client,
        journal: &Journal,
        run: &RunKey,
        written: &mut watch::Receiver<Option<Record>>,
        leaving: &mut watch::Receiver<Option<Instant>>,
    ) -> Told {
        self.steps.mark_unchanged();
        let steps = match self.heard {
            Heard::Enough => return Told::All,
            Heard::Unknown => Vec::new(),
            Heard::Through(after) => {
                let log = journal.steps();
                match log.after(after, STEPS_AT_ONCE, self.bytes_at_once) {
                    Ok(steps) if steps.is_empty() => return Told::All,
                    Ok(steps) => steps,
                    Err(error) => return self.no_more_steps(journal, "steps_unreadable", &error),
                }
            }
        };
        let early = self.next_steps.saturating_duration_since(Instant::now());
        if (1..STEPS_AT_ONCE).contains(&steps.len())
            && !early.is_zero()
            && leaving.borrow().is_none()
        {
            pause(early, written, leaving).await;
            return Told::Part;
        }
        let answer = client.send_run_steps(run, &steps).await;
        self.next_steps = Instant::now() + STEPS_EVERY;
        let taken = match answer {
            Ok(taken) => taken,
            Err(error) => {
                return match Deaf::of(&error) {
                    Deaf::ForNow => {
                        tracing::debug!(code = error.code(), "the server did not hear the steps");
                        if matches!(error, ClientError::Timeout { .. }) {
                            self.bytes_at_once /= 2;
                        }
                        Told::Unheard
                    }
                    Deaf::ToThisReport => {
                        self.no_more_steps(journal, "steps_refused", &error.code())
                    }
                    Deaf::ToThisMachine => {
                        self.no_more_steps(journal, "steps_unsupported", &error.code())
                    }
                    Deaf::Closed(closed) => Told::Closed(closed),
                };
            }
        };
        self.bytes_at_once = (self.bytes_at_once + BYTES_MORE).min(BYTES_AT_ONCE);
        if let Heard::Unknown = self.heard
            && let Err(error) = journal.steps().go_on_after(taken.after)
        {
            return self.no_more_steps(journal, "steps_unreadable", &error);
        }
        self.heard = match self.heard {
            _ if taken.full => Heard::Enough,
            // It has a step this machine lost, and takes none of those after it.
            Heard::Through(after) if after == taken.after => Heard::Enough,
            Heard::Unknown | Heard::Through(_) | Heard::Enough => Heard::Through(taken.after),
        };
        Told::Part
    }

    /// Goes on without telling the steps, which `why` names in the run's log.
    fn no_more_steps(&mut self, journal: &Journal, why: &str, detail: &dyn Display) -> Told {
        journal.note(&format!("{why} {detail}"));
        self.heard = Heard::Enough;
        Told::All
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::json;
    use yw_client::private_file::Principal;
    use yw_domain::run::step::{RunStepBody, StepText};
    use yw_fake_endpoints::{FakeHttp, HttpAnswer, HttpRequest};
    use yw_run::{StepSink, ToldStep};

    use super::super::changes::tests::client_of;
    use super::*;

    #[tokio::test]
    async fn steps_a_slow_connection_cannot_carry_at_once_go_in_smaller_batches() {
        let server = FakeHttp::responding(Arc::new(|request: &HttpRequest| {
            let body: serde_json::Value = serde_json::from_slice(&request.body).unwrap();
            let last = body["steps"].as_array().and_then(|steps| steps.last());
            let after = last.map_or(0, |step| step["seq"].as_u64().unwrap());
            let answer = HttpAnswer::new(200, &json!({"after": after, "full": false}).to_string());
            if request.body.len() > 300_000 {
                answer.delayed(Duration::from_secs(30))
            } else {
                answer
            }
        }))
        .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let key = RunKey::parse("r-0123456789ab").unwrap();
        let journal = Journal::of(dir.path(), &key, Principal::from_env(&|_| None));
        let _driving = journal.drive().unwrap().unwrap();
        for _ in 0..40 {
            journal.steps().told(ToldStep {
                agent: None,
                body: RunStepBody::Said {
                    text: StepText::of(&"a".repeat(StepText::MAX_BYTES)),
                    review: None,
                },
            });
        }
        // The work is over, so no batch waits for others to go with it.
        let (_leave, mut leaving) = watch::channel(Some(Instant::now()));
        let client = client_of(&server);
        let mut written = journal.written();
        let mut steps = ToldSteps::new(&journal);
        let mut tries = 0;
        while !matches!(
            steps
                .tell_steps(&client, &journal, &key, &mut written, &mut leaving)
                .await,
            Told::All
        ) {
            tries += 1;
            assert!(tries < 30, "{:?}", steps.heard);
        }
        assert!(matches!(steps.heard, Heard::Through(40)));
    }
}
