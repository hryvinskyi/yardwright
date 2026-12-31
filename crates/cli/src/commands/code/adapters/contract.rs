//! A program that speaks the contract of yw.

use std::thread;
use std::time::{Duration, Instant};

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use yw_code_graph::ports::{About, AdapterFault, AskedAt, FaultKind, RunningAdapter};
use yw_code_model::adapter::{
    Asked, FactsVersionAsked, FactsVersionStated, Fault, FetchedFacts, FetchedFile, FileAsked,
    Host, Initialize, Initialized, Located, Operation, OverviewAsked, OverviewStated, PROTOCOL,
    faults,
};
use yw_code_model::names::Language;

use super::host::{Hello, Launch};
use super::process::{Listener, Process};

/// How long is waited before a program that is not ready is asked once more.
const PAUSE: Duration = Duration::from_millis(250);

/// A program that was greeted.
pub(super) struct Contract {
    process: Process,
    timeout: Duration,
}

/// The host does nothing for a program that it did not ask for.
struct Nobody;

impl Listener for Nobody {
    fn question(&mut self, _method: &str, _params: &Value) -> Value {
        Value::Null
    }

    fn notice(&mut self, _message: &[u8]) {}
}

impl Contract {
    /// Greets a program, and waits until it knows the commit when it is to give facts.
    pub(super) fn greet(
        process: Process,
        launch: &Launch<'_>,
        about: &About<'_>,
    ) -> Result<(Self, Hello), AdapterFault> {
        let until = Instant::now() + launch.start;
        let mut contract = Self {
            process,
            timeout: launch.timeout,
        };
        let hello = Initialize {
            protocol: PROTOCOL,
            host: Host {
                name: env!("CARGO_PKG_NAME").to_owned(),
                version: env!("CARGO_PKG_VERSION").to_owned(),
            },
            root: about.root.display().to_string(),
            revision: about.revision.clone(),
            layer: about.layer,
            languages: launch.languages.clone(),
            granted: launch.granted.clone(),
            deadline_ms: u64::try_from(launch.timeout.as_millis()).unwrap_or(u64::MAX),
        };
        let answer = contract.ask_within("initialize", &hello, launch.start)?;
        let answer = answer.map_err(|fault| AdapterFault::broken(told(&fault)))?;
        let hello = Initialized::read(answer);
        let hello = hello.map_err(|error| AdapterFault::broken(error.to_string()))?;
        if launch.granted.contains(&Operation::Facts) {
            contract.wait_for_facts(about, until, launch.start)?;
        }
        contract.process.look();
        let languages: Vec<Language> = hello.languages.clone();
        Ok((
            contract,
            Hello {
                version: hello.adapter.version.clone(),
                operations: hello.offers(),
                languages: Some(languages),
            },
        ))
    }

    /// Waits `until` it can give facts, which is `limit` after it was started.
    fn wait_for_facts(
        &mut self,
        about: &About<'_>,
        until: Instant,
        limit: Duration,
    ) -> Result<(), AdapterFault> {
        let asked = FactsVersionAsked {
            revision: about.revision.clone(),
        };
        // The time that is left for one more question says nothing of how long it had in all.
        let mut last = "it was not ready to give facts";
        let too_late = |last: &str| {
            AdapterFault::silent(format!(
                "{last} after {} ms: start_ms in its entry gives it longer",
                limit.as_millis()
            ))
        };
        loop {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(too_late(last));
            }
            let answer = self.ask_within("facts/version", &asked, left);
            let answer = answer.map_err(|fault| {
                if fault.kind == FaultKind::Silent {
                    too_late(last)
                } else {
                    fault
                }
            })?;
            match answer {
                Ok(stated) => {
                    let stated: FactsVersionStated = read(stated)?;
                    if stated.revision == *about.revision {
                        return Ok(());
                    }
                    return Err(AdapterFault::broken(format!(
                        "answered for another version: what it knows is of {}",
                        stated.revision
                    )));
                }
                Err(fault) if fault.code == faults::NOT_READY => {
                    last = "it is still at work on its index";
                    thread::sleep(PAUSE.min(until.saturating_duration_since(Instant::now())));
                }
                // One without an index of its own has nothing to say of a version.
                Err(fault)
                    if [faults::UNSUPPORTED, faults::NO_SUCH_METHOD].contains(&fault.code) =>
                {
                    return Ok(());
                }
                Err(fault) => return Err(AdapterFault::broken(told(&fault))),
            }
        }
    }

    fn ask_within(
        &mut self,
        method: &str,
        params: &impl Serialize,
        limit: Duration,
    ) -> Result<Result<Value, Fault>, AdapterFault> {
        self.process.ask(method, params, limit, &mut Nobody)
    }

    fn ask<T: DeserializeOwned>(
        &mut self,
        operation: Operation,
        params: &impl Serialize,
    ) -> Result<T, AdapterFault> {
        let answer = self.ask_within(operation.method(), params, self.timeout)?;
        read(answer.map_err(|fault| match fault.code {
            // It may know the next time, so that nothing is kept of this one.
            faults::NOT_READY => AdapterFault::silent("it is still at work on its index"),
            faults::OTHER_REVISION => {
                AdapterFault::broken(format!("answered for another version: {}", told(&fault)))
            }
            _ => AdapterFault::refused(told(&fault)),
        })?)
    }
}

/// An error in the words of the program.
fn told(fault: &Fault) -> String {
    const MOST: usize = 300;
    let message: String = fault.message.chars().take(MOST).collect();
    if message.is_empty() {
        format!("it answered with the error {}", fault.code)
    } else {
        format!("it answered with the error {}: {message}", fault.code)
    }
}

fn read<T: DeserializeOwned>(answer: Value) -> Result<T, AdapterFault> {
    serde_json::from_value(answer)
        .map_err(|_| AdapterFault::refused("its answer has not the form of the contract"))
}

impl RunningAdapter for Contract {
    fn facts(&mut self, file: &FileAsked) -> Result<FetchedFile, AdapterFault> {
        let asked = FetchedFacts { files: vec![file] };
        let mut fetched: FetchedFacts<FetchedFile> = self.ask(Operation::Facts, &asked)?;
        match (fetched.files.pop(), fetched.files.is_empty()) {
            (Some(file), true) => Ok(file),
            _ => Err(AdapterFault::refused("it did not answer for one file")),
        }
    }

    fn locate(&mut self, operation: Operation, at: AskedAt<'_>) -> Result<Located, AdapterFault> {
        let asked = Asked {
            address: at.place.clone(),
        };
        self.ask(operation, &asked)
    }

    fn overview(&mut self, question: &str) -> Result<String, AdapterFault> {
        let asked = OverviewAsked {
            question: question.to_owned(),
        };
        let stated: OverviewStated = self.ask(Operation::Overview, &asked)?;
        Ok(stated.text)
    }
}

impl Drop for Contract {
    fn drop(&mut self) {
        self.process.say_farewell(None, &mut Nobody);
    }
}
