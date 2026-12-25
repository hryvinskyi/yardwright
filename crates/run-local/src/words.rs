//! What the person who runs a run says to it while it is under way.

use yw_domain::item::SendingKey;
use yw_domain::run::words::SaidToRun;
use yw_run::Run;

/// Keeps what is said to one run until the run has written it down.
pub trait Words {
    /// What waits to be heard; `None` when nothing does or nobody can tell now. The same is given
    /// again until [`Words::written_down`] names it.
    fn waiting(&self) -> Option<SaidToRun>;

    /// Lets go of the words under `key`: the run has written them down.
    fn written_down(&self, key: &SendingKey);
}

/// What waits in `words` that `run` does not know. What it knows was written down by a process that
/// ended before it could say so, and is let go of now.
pub fn unheard(words: &dyn Words, run: &Run) -> Option<SaidToRun> {
    let said = words.waiting()?;
    if run.knows(&said.key) {
        words.written_down(&said.key);
        return None;
    }
    Some(said)
}

/// What the run's next work is to be, as far as its person said so. Once a limit keeps it from
/// starting an agent, nothing is asked for: what they say waits, and the work there is goes on.
pub fn next_words(words: &dyn Words, run: &Run) -> Option<SaidToRun> {
    if run.limit_before_agent().is_some() {
        return None;
    }
    unheard(words, run)
}
