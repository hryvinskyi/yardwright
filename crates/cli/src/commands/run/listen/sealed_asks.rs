//! What a listener that takes commands is asked under the seal of its code. The code is drawn when it
//! begins to listen and is in its memory alone: it reaches the terminal, and no file, server or
//! process.

use std::time::Instant;

use ring::rand::SystemRandom;

use yw_client::sealing::{AskNumber, Code, Seal, SealingError};
use yw_domain::run::commands::{CommandsAnswer, CommandsClosed};
use yw_domain::run::machine_ask::{MachineAnswer, MachineAsk};
use yw_domain::run::machine_pipelines::{PipelinesAnswer, PipelinesClosed};
use yw_domain::run::machine_project::{ProjectAnswer, ProjectClosed};
use yw_domain::run::setup::SealedText;
use yw_domain::run::tools::{ToolsAnswer, ToolsClosed};
use yw_domain::session::CheckoutToken;
use yw_domain::worktree::settings::{PoolAnswer, PoolClosed};

use super::heard::{Before, Heard};
use crate::failure::Failure;

/// Opens what is sealed with a code and seals the answers. It is never printed whole.
pub(super) struct SealedAsks {
    code: Code,
    seal: Seal,
    random: SystemRandom,
    heard: Heard,
}

/// What came out of a sealed text.
pub(super) enum Opened {
    /// An ask that was not answered yet: its number, and what is asked where this machine knows that.
    New(AskNumber, Option<MachineAsk>),
    /// One that was, and its answer sealed anew; `None` when it cannot be sealed now.
    Again(Option<SealedText>),
    /// Nothing that is to be done or can be answered: it was sealed with another code, or answered so
    /// long ago that the answer is not known, or it asks for a change that a page waits for no more.
    Not,
}

/// Why an answer is not passed on.
enum Unsealed {
    /// It is longer than what is passed on.
    TooLong,
    /// The system gave no random bytes to seal it with.
    NotNow,
}

impl SealedAsks {
    /// Those of `checkout`, under a new code.
    ///
    /// # Errors
    /// A [`Failure`] when the system gives no random bytes.
    pub fn drawn(checkout: &CheckoutToken) -> Result<Self, Failure> {
        let random = SystemRandom::new();
        let no_code = |error: SealingError| {
            Failure::config(
                "no_code",
                format!("No code can be made for the commands of this machine: {error}."),
            )
        };
        let code = Code::draw(&random).map_err(no_code)?;
        Ok(Self {
            seal: Seal::new(&code, checkout).map_err(no_code)?,
            code,
            random,
            heard: Heard::default(),
        })
    }

    /// Shows the code on the terminal, and what it is for.
    pub fn show_code(&self) {
        println!(
            "The commands that runs execute on this machine, what their agents are given, the pipelines they follow and the pool of worktrees they work in can be read and changed in the browser, and the project here can be looked at for commands to take, with this code: {}",
            *self.code.grouped()
        );
        println!(
            "Type it in the web Settings, under My machines, where you change how runs work here. It is good until this listening ends. Whoever has it and your token changes what runs execute here, sees what the project says of its commands, and reads what the agents are given, passwords too. Give it to nobody."
        );
    }

    /// Opens `sealed`. What does not open is told on the terminal, though not each time. A change that a
    /// page gives up is remembered here, before anything is read for the page: it is told whether the
    /// change was made, and that has to stay so.
    pub fn open(&mut self, sealed: &SealedText, now: Instant) -> Opened {
        let Ok((number, body)) = self.seal.open_ask(sealed.as_str()) else {
            if self.heard.is_to_tell(now) {
                println!(
                    "Something from the browser did not open with the code of this machine, and nothing was done. If you typed the code, compare it: {}",
                    *self.code.grouped()
                );
            }
            return Opened::Not;
        };
        match self.heard.before(&number) {
            Before::Never => self.first_seen(number, &body),
            Before::Answered(answer) => Opened::Again(self.sealed(&number, answer).ok()),
            Before::Forgotten => Opened::Not,
        }
    }

    /// What the ask `number` is, which came for the first time with this `body`.
    fn first_seen(&mut self, number: AskNumber, body: &[u8]) -> Opened {
        // Why it is not understood is not logged: that would quote the body.
        let Ok(ask) = serde_json::from_slice::<MachineAsk>(body) else {
            return Opened::New(number, None);
        };
        if let Some(key) = ask.gives_up() {
            self.heard.give_up(key.clone());
        }
        if ask.change().is_some_and(|key| self.heard.is_given_up(key)) {
            return Opened::Not;
        }
        Opened::New(number, Some(ask))
    }

    /// The `answer` to the ask `number`, sealed, and remembered for when the same ask comes again. In
    /// place of one that is too long to be passed on it says that what was asked about cannot be shown.
    /// `None` when nothing can be sealed now.
    pub fn answer(&mut self, number: AskNumber, answer: &MachineAnswer) -> Option<SealedText> {
        let whole = body_of(answer)?;
        let (body, sealed) = match self.sealed(&number, &whole) {
            Ok(sealed) => (whole, sealed),
            Err(Unsealed::TooLong) => {
                let closed = body_of(&unusable(answer))?;
                let sealed = self.sealed(&number, &closed).ok()?;
                (closed, sealed)
            }
            Err(Unsealed::NotNow) => return None,
        };
        self.heard.keep(number, body);
        Some(sealed)
    }

    fn sealed(&self, number: &AskNumber, body: &[u8]) -> Result<SealedText, Unsealed> {
        let sealed = self
            .seal
            .seal_answer(number, body, &self.random)
            .map_err(|error| {
                tracing::debug!(%error, "an answer could not be sealed");
                Unsealed::NotNow
            })?;
        SealedText::try_from(sealed).map_err(|_| Unsealed::TooLong)
    }
}

/// What says in place of `answer` that the file it tells of cannot be used, or that there is too much of the
/// project to be shown; of a check it says what was found without the reasons.
fn unusable(answer: &MachineAnswer) -> MachineAnswer {
    match answer {
        MachineAnswer::Commands(_) => {
            MachineAnswer::Commands(CommandsAnswer::Closed(CommandsClosed::Unusable))
        }
        MachineAnswer::Pool(_) => MachineAnswer::Pool(PoolAnswer::Closed(PoolClosed::Unusable)),
        MachineAnswer::Tools(_) => MachineAnswer::Tools(ToolsAnswer::Closed(ToolsClosed::Unusable)),
        MachineAnswer::Project(_) => {
            MachineAnswer::Project(ProjectAnswer::Closed(ProjectClosed::TooLong))
        }
        MachineAnswer::Pipelines(_) => {
            MachineAnswer::Pipelines(PipelinesAnswer::Closed(PipelinesClosed::TooLong))
        }
        MachineAnswer::Check(check) => MachineAnswer::Check(check.without_reasons()),
        MachineAnswer::NotUnderstood => MachineAnswer::NotUnderstood,
    }
}

/// An answer as it travels under the seal.
fn body_of(answer: &MachineAnswer) -> Option<Vec<u8>> {
    serde_json::to_vec(answer)
        .inspect_err(|error| tracing::debug!(%error, "an answer could not be written"))
        .ok()
}

#[cfg(test)]
#[path = "sealed_asks_tests.rs"]
mod tests;
