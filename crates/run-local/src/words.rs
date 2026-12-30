//! What the person who runs a run says to it while it is under way.

use yw_domain::item::SendingKey;
use yw_domain::run::sessions::{PutOff, RunSessions};
use yw_domain::run::words::SaidToRun;
use yw_run::Run;

use crate::rounds::Progress;

/// What a run hears when it asks whether anything was said to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Heard {
    /// Nobody can tell now.
    Unknown,
    /// Nothing waits.
    Nothing,
    /// These words, which are the run's from now on.
    Said(SaidToRun),
    /// Words wait on, as this machine cannot do what is asked for with them.
    PutOff(PutOff),
}

/// Keeps what is said to one run until the run has written it down.
pub trait Words {
    /// What `run`, which had these `sessions`, hears now. The same words are given again until
    /// [`Words::written_down`] names them.
    fn waiting(&self, run: &Run, sessions: Option<&RunSessions>) -> Heard;

    /// Lets go of the words under `key`: the run has written them down.
    fn written_down(&self, key: &SendingKey);
}

impl Progress {
    /// What the run's next work is to be, as far as its person said so in `words`. Once a limit keeps it
    /// from starting an agent, and while it hears no words ([`Run::hears_words`]), nothing is asked for:
    /// what they say waits, and the work there is goes on.
    /// Words that wait because they cannot be done here are noted for whoever is told of the run.
    ///
    /// What the run knows already was written down by a process that ended before it could say so, and
    /// is let go of.
    pub fn next_words(&mut self, words: &dyn Words) -> Option<SaidToRun> {
        let run = self.run.clone();
        self.next_words_at(&run, words)
    }

    /// The same for the run as it is where it stands as `run`.
    pub(crate) fn next_words_at(&mut self, run: &Run, words: &dyn Words) -> Option<SaidToRun> {
        if !run.hears_words() || run.limit_before_agent().is_some() {
            return None;
        }
        match words.waiting(run, self.sessions.as_ref()) {
            Heard::Unknown => None,
            Heard::Nothing => {
                self.puts_off(None);
                None
            }
            Heard::PutOff(put_off) => {
                self.puts_off(Some(put_off));
                None
            }
            Heard::Said(said) => {
                self.puts_off(None);
                if self.run.knows(&said.key) {
                    words.written_down(&said.key);
                    return None;
                }
                Some(said)
            }
        }
    }

    /// Notes which words wait because they cannot be done here, or that none do. A run that nobody is
    /// told the sessions of has no place for it.
    pub fn puts_off(&mut self, put_off: Option<PutOff>) {
        let sessions = self.sessions.take();
        self.sessions = sessions.map(|sessions| sessions.putting_off(put_off));
    }
}
