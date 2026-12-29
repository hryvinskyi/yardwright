//! What the member says to the agent of a run, asked of the server by the process at the run's work.
//! That process waits on other programs most of the time, so a thread of its own does the asking.

use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{Receiver, Sender, SyncSender, channel, sync_channel};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use rand::RngExt as _;
use tokio::sync::watch;

use yw_client::{Client, ClientError, ClientOptions};
use yw_domain::item::SendingKey;
use yw_domain::run::RunKey;
use yw_domain::run::words::{RunWords, SaidToRun, WordPicture, WordPictures};
use yw_run::Run;
use yw_run_local::{WordPictureFiles, Words};

use super::binding::Binding;
use super::journal::Journal;
use super::word_pictures::{asked_to, bring};
use crate::context::{Connection, Context};
use crate::failure::Failure;

/// How long the run's work waits for the server to say whether anything was said.
const PATIENCE: Duration = Duration::from_secs(5);

/// What the member wants of the words their run hears.
pub(super) enum Telling<'a> {
    /// Say these; `-` reads them from standard input.
    Say(&'a str),
    /// Say these in place of what waits.
    Instead(&'a str),
    /// Take back what waits.
    TakeBack,
}

/// Does what `telling` asks for with what the agent of run `key` hears, on whichever machine of the
/// member's it works.
///
/// # Errors
/// A [`Failure`] when there are no words or too many, when nothing waits that could be replaced or
/// taken back, when an agent of a run asks, when the server cannot be reached, or when it refuses
/// them: the run is over, waits for an answer or has not heard what was said before.
pub(super) async fn tell(
    key: &RunKey,
    telling: &Telling<'_>,
    ctx: &Context,
) -> Result<(), Failure> {
    if Binding::requested(ctx.env()) {
        return Err(Failure::refused(
            "run_told_by_an_agent",
            "This is an agent's work in a run. What a run is told comes from the person who runs it, so nothing was said.",
        ));
    }
    let said = match telling {
        Telling::Say(words) | Telling::Instead(words) => Some(said(words)?),
        Telling::TakeBack => None,
    };
    let connection = ctx.connect().await?;
    let client = &connection.client;
    let waits = match telling {
        Telling::Say(_) => None,
        Telling::Instead(_) | Telling::TakeBack => {
            let waits = client.words_waiting_for(key).await;
            Some(waits.map_err(|error| connection.failed(error))?.ok_or_else(|| {
                Failure::refused(
                    "run_words_heard",
                    format!("Nothing you said to run {key} waits any more: it has heard it, or you took it back."),
                )
            })?.key)
        }
    };
    let (done, line) = if let Some(said) = said {
        client
            .say_to_run(key, &said, waits.as_ref())
            .await
            .map_err(|error| connection.failed(error))?;
        (
            serde_json::json!({ "run": key, "key": said.key }),
            format!(
                "Told. Run {key} hears it between two pieces of its work. When its pull request waits for you, have it go on: yw run resume {key}"
            ),
        )
    } else {
        if let Some(waits) = &waits {
            client
                .take_back_from_run(key, waits)
                .await
                .map_err(|error| connection.failed(error))?;
        }
        (
            serde_json::json!({ "run": key, "taken_back": waits }),
            format!("Taken back. Run {key} does not hear it."),
        )
    };
    ctx.printer.show(&done, || line);
    Ok(())
}

/// `words` as they are sent, under a key of their own.
fn said(words: &str) -> Result<SaidToRun, Failure> {
    let read;
    let words = if words == "-" {
        read = std::io::read_to_string(std::io::stdin().lock()).map_err(|_| {
            Failure::config(
                "no_words",
                "What to say could not be read from standard input.",
            )
        })?;
        &read
    } else {
        words
    };
    let text = RunWords::parse(words)
        .map_err(|error| Failure::config("invalid_words", format!("{error}.")))?;
    Ok(SaidToRun {
        key: SendingKey::from_bytes(rand::rng().random()),
        text,
        pictures: WordPictures::default(),
    })
}

/// What waits for `run` and it does not know, left for its member to change until the run takes it. Its
/// pictures are copied here, unless somebody asks for the run to `stop` meanwhile.
///
/// # Errors
/// A [`Failure`] when the server does not say, or when a picture cannot be copied.
pub(super) async fn look(
    connection: &Connection,
    journal: &Journal,
    run: &Run,
    stop: &AtomicBool,
) -> Result<Option<SaidToRun>, Failure> {
    let waits = connection.client.words_waiting_for(run.key());
    let waits = answered(connection, waits).await?;
    pictured(connection, journal, run, waits, stop).await
}

/// What waits for `run` and it does not know, which its member can no longer change. Its pictures are
/// copied here, as [`look`] does.
///
/// # Errors
/// As [`look`].
pub(super) async fn take(
    connection: &Connection,
    journal: &Journal,
    run: &Run,
    stop: &AtomicBool,
) -> Result<Option<SaidToRun>, Failure> {
    let waits = connection.client.take_run_words(run.key());
    let waits = answered(connection, waits).await?;
    pictured(connection, journal, run, waits, stop).await
}

/// `waits` with a copy of each of its pictures, unless `run` knows it already.
async fn pictured(
    connection: &Connection,
    journal: &Journal,
    run: &Run,
    waits: Option<SaidToRun>,
    stop: &AtomicBool,
) -> Result<Option<SaidToRun>, Failure> {
    let waits = unknown_to(run, connection, waits).await;
    if let Some(said) = &waits {
        let copies = WordPictureFiles::beside(&journal.records());
        let pictures = said.pictures.all().iter();
        let stopped = asked_to(stop);
        bring(&connection.client, run.key(), &copies, pictures, stopped).await?;
    }
    Ok(waits)
}

/// Tells the server that run `key` has written down the words sent under `sending`. When it does not
/// hear it, it hears it the next time the run asks.
pub(super) async fn let_go(connection: &Connection, key: &RunKey, sending: &SendingKey) {
    if let Err(error) = within(connection.client.run_wrote_down(key, sending)).await {
        let code = error.as_ref().map_or("timeout", ClientError::code);
        tracing::debug!(code, "the server did not hear that the run has the words");
    }
}

/// `waits`, unless `run` wrote it down before the server could hear so.
async fn unknown_to(
    run: &Run,
    connection: &Connection,
    waits: Option<SaidToRun>,
) -> Option<SaidToRun> {
    match waits {
        Some(said) if run.knows(&said.key) => {
            let_go(connection, run.key(), &said.key).await;
            None
        }
        waits => waits,
    }
}

/// What the server answers: nothing, when it keeps no words for runs or was not told of this one yet.
async fn answered(
    connection: &Connection,
    asking: impl Future<Output = Result<Option<SaidToRun>, ClientError>>,
) -> Result<Option<SaidToRun>, Failure> {
    match within(asking).await {
        Ok(waits) => Ok(waits),
        Err(Some(ClientError::ServerTooOld { .. })) => Ok(None),
        Err(Some(error)) if error.code() == "not_found" => Ok(None),
        Err(Some(error)) => Err(connection.failed(error)),
        Err(None) => Err(Failure::unreachable(
            "run_words_unread",
            "The server did not say in time whether you said anything to the run. Try again.",
        )),
    }
}

/// What the server keeps for one run.
pub(super) struct SaidOnServer {
    /// None once nothing more is asked, or when it cannot be.
    questions: Option<Sender<Question>>,
    thread: Option<JoinHandle<()>>,
    /// Holds true once the run ends without what is still on its way.
    leaves: watch::Sender<bool>,
}

enum Question {
    /// What waits.
    Waiting {
        /// When whoever asks goes on without an answer.
        until: Instant,
        answer: SyncSender<Option<SaidToRun>>,
    },
    /// The run wrote these down.
    WrittenDown(SendingKey),
}

impl SaidOnServer {
    /// What is said to `run`, whose agents find the pictures beside its `journal`. When it cannot be
    /// asked for at all, the run goes on without it.
    pub(super) fn to(connection: &Connection, journal: &Journal, run: &Run) -> Self {
        let (questions, asked) = channel();
        let (leaves, leaving) = watch::channel(false);
        let started = connection
            .client
            .separate(ClientOptions::default())
            .map_err(std::io::Error::other)
            .and_then(|client| {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()?;
                let asking = Asking {
                    client,
                    run: run.key().clone(),
                    copies: WordPictureFiles::beside(&journal.records()),
                    had: run.word_pictures().cloned().collect(),
                    leaving,
                };
                thread::Builder::new()
                    .name("yw-run-words".to_owned())
                    .spawn(move || runtime.block_on(asking.answer(&asked)))
            });
        let (questions, thread) = match started {
            Ok(thread) => (Some(questions), Some(thread)),
            Err(error) => {
                tracing::debug!(%error, "nobody can say anything to the run");
                (None, None)
            }
        };
        Self {
            questions,
            thread,
            leaves,
        }
    }
}

impl Words for SaidOnServer {
    fn waiting(&self) -> Option<SaidToRun> {
        let (answer, answered) = sync_channel(1);
        let until = Instant::now() + PATIENCE;
        let question = Question::Waiting { until, answer };
        self.questions.as_ref()?.send(question).ok()?;
        answered.recv_timeout(PATIENCE).ok().flatten()
    }

    fn written_down(&self, key: &SendingKey) {
        if let Some(questions) = &self.questions
            && questions.send(Question::WrittenDown(key.clone())).is_err()
        {
            tracing::debug!("the thread that asks what is said to the run ended early");
        }
    }
}

impl Drop for SaidOnServer {
    /// Waits for the server to hear what the run wrote down, each request for [`PATIENCE`] at most, and
    /// for no picture.
    fn drop(&mut self) {
        self.leaves.send_replace(true);
        self.questions = None;
        if let Some(thread) = self.thread.take()
            && thread.join().is_err()
        {
            tracing::debug!("the thread that asks what is said to the run ended early");
        }
    }
}

/// The thread's side of [`SaidOnServer`].
struct Asking {
    client: Client,
    run: RunKey,
    copies: WordPictureFiles,
    /// The pictures of the words that the run has.
    had: Vec<WordPicture>,
    /// Holds true once the run ends without what is still on its way.
    leaving: watch::Receiver<bool>,
}

impl Asking {
    /// Answers each question in turn, until nobody asks any more or the server turns out to keep
    /// nothing for runs.
    async fn answer(mut self, asked: &Receiver<Question>) {
        for question in asked {
            let heard = match question {
                Question::Waiting { until, answer } => self.waiting(until).await.map(|said| {
                    // Whoever asked may have gone on without it, and is given it the next time.
                    let _ = answer.send(said);
                }),
                Question::WrittenDown(key) => {
                    within(self.client.run_wrote_down(&self.run, &key)).await
                }
            };
            match heard {
                Ok(()) => {}
                Err(Some(ClientError::ServerTooOld { .. })) => return,
                Err(error) => {
                    let code = error.as_ref().map_or("timeout", ClientError::code);
                    tracing::debug!(code, "the server was not asked what is said to the run");
                }
            }
        }
    }

    /// What waits, taken from its member's hands once all its pictures are here: until then they can
    /// change it. None when a picture is not here, and when nobody waits for the answer after `until`.
    async fn waiting(&mut self, until: Instant) -> Result<Option<SaidToRun>, Option<ClientError>> {
        if self.is_over(until) {
            return Ok(None);
        }
        let waits = within(self.client.words_waiting_for(&self.run)).await?;
        self.keep_only_with(waits.as_ref());
        let Some(waits) = waits else {
            return Ok(None);
        };
        if !self.has_brought(&waits).await || self.is_over(until) {
            return Ok(None);
        }
        // They may have said something else meanwhile.
        let Some(taken) = within(self.client.take_run_words(&self.run)).await? else {
            return Ok(None);
        };
        self.had.extend_from_slice(taken.pictures.all());
        Ok(self.has_brought(&taken).await.then_some(taken))
    }

    /// Whether an answer after `until` reaches nobody by now.
    fn is_over(&self, until: Instant) -> bool {
        *self.leaving.borrow() || Instant::now() >= until
    }

    /// Removes the copies that neither the run nor what `waits` for it has: its member took them back.
    fn keep_only_with(&self, waits: Option<&SaidToRun>) {
        let waiting = waits.into_iter().flat_map(|said| said.pictures.all());
        if let Err(error) = self.copies.keep_only(self.had.iter().chain(waiting)) {
            tracing::debug!(%error, "a picture that was taken back could not be removed");
        }
    }

    /// Copies the pictures of `said` here, however long it takes: the next question finds them. Whether
    /// they all are here that the server has.
    async fn has_brought(&self, said: &SaidToRun) -> bool {
        let mut leaving = self.leaving.clone();
        let left = async move {
            // Nobody waits for the thread any more when the sender is gone.
            let _ = leaving.wait_for(|leaves| *leaves).await;
        };
        let pictures = said.pictures.all().iter();
        match bring(&self.client, &self.run, &self.copies, pictures, left).await {
            Ok(()) => !*self.leaving.borrow(),
            Err(failure) => {
                tracing::debug!(
                    code = failure.code,
                    "a picture of what was said is not here"
                );
                false
            }
        }
    }
}

/// The answer, or its error; none when it did not come in time.
async fn within<T>(
    asking: impl Future<Output = Result<T, ClientError>>,
) -> Result<T, Option<ClientError>> {
    match tokio::time::timeout(PATIENCE, asking).await {
        Ok(answer) => answer.map_err(Some),
        Err(_) => Err(None),
    }
}
