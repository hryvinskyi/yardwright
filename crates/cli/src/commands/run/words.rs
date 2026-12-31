//! What the member says to the agent of a run, asked of the server by the process at the run's work.
//! That process waits on other programs most of the time, so a thread of its own does the asking.

mod pictures;

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{Receiver, Sender, SyncSender, channel, sync_channel};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use rand::RngExt as _;
use serde::Serialize;
use tokio::sync::watch;

use yw_client::api::NewRunWords;
use yw_client::{Client, ClientError, ClientOptions};
use yw_domain::item::SendingKey;
use yw_domain::run::RunKey;
use yw_domain::run::turns::{GoBack, GoBackTo};
use yw_domain::run::wishes::{ChosenAgents, ReviewWish, TakesWithWords, WishKind, WordsWish};
use yw_domain::run::words::{PictureKeys, RunWords, SaidToRun, WordPicture};
use yw_run::Run;
use yw_run::sessions::RunSessions;
use yw_run_local::{Heard, Trees, WordPictureFiles, Words, wishes_done};

use self::pictures::ReadPictures;
use super::binding::Binding;
use super::journal::Journal;
use super::takeover::{LeftWaiting, Takeovers, outlasts_work};
use super::way_back::request_in;
use super::word_pictures::{asked_to, bring};
use crate::context::{Connection, Context};
use crate::failure::Failure;

/// How long the run's work waits for the server to say whether anything was said.
const PATIENCE: Duration = Duration::from_secs(5);

/// How many times a run looks for words and finds that others took their place before it had them.
/// Whoever goes on changing them longer than that is not done with them, and they wait.
const MOST_LOOKS: usize = 5;

/// What is said to a reviewer when the member asks for a review without words of their own.
pub(super) const LOOK_OVER: &str = "Look over the work as it stands.";

/// What the member wants of the words their run hears.
pub(super) enum Telling<'a> {
    /// Say something.
    Say(ToSay<'a>),
    /// Take back what waits.
    TakeBack,
}

/// What a member says to their run.
pub(super) struct ToSay<'a> {
    /// The words; `-` reads them from standard input.
    pub(super) words: &'a str,
    /// The files of the pictures that go with them.
    pub(super) pictures: &'a [PathBuf],
    /// Whether they take the place of what waits, whose pictures stay unless there are some here.
    pub(super) instead: bool,
    /// What is asked for together with them, or nothing; `None` leaves what was asked for with the
    /// words they take the place of.
    pub(super) wish: Option<Option<WordsWish>>,
}

/// What the run was told, as a program reads it.
#[derive(Serialize)]
struct Told<'a> {
    run: &'a RunKey,
    key: &'a SendingKey,
    /// The pictures this sending named; absent when it named none, as those of the words it took the
    /// place of may go with it.
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    pictures: &'a [WordPicture],
    /// What is asked for with these words, also when it was asked for with those they took the place
    /// of; absent when nothing is.
    #[serde(skip_serializing_if = "Option::is_none")]
    wish: Option<&'a WordsWish>,
}

/// Does what `telling` asks for with what the agent of run `key` hears, on whichever machine of the
/// member's it works.
///
/// # Errors
/// A [`Failure`] when there are no words or too many, when a picture is none the server could take,
/// when nothing waits that could be replaced or taken back, when an agent of a run asks, when the
/// server cannot be reached or knows nothing of what is asked for with the words, or when it refuses
/// them: the run is over, waits for an answer, has not heard what was said before or cannot do what is
/// asked for.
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
    match telling {
        Telling::Say(to_say) => say(key, to_say, ctx).await,
        Telling::TakeBack => take_back(key, ctx).await,
    }
}

/// Says something to run `key`: its pictures go first, and do not stay when the words are not taken.
async fn say(key: &RunKey, to_say: &ToSay<'_>, ctx: &Context) -> Result<(), Failure> {
    let text = written(to_say.words)?;
    let pictures = ReadPictures::from(to_say.pictures)?;
    let connection = ctx.connect().await?;
    if let Some(Some(_)) = &to_say.wish {
        require_sessions(&connection).await?;
    }
    let replaced = if to_say.instead {
        Some(waiting(&connection, key).await?)
    } else {
        None
    };
    let said = NewRunWords {
        key: SendingKey::from_bytes(rand::rng().random()),
        text,
        instead_of: replaced.as_ref().map(|said| said.key.clone()),
        pictures: pictures.named(),
        wish: to_say.wish.clone(),
    };
    let sent = pictures.send(&connection, key).await?;
    if let Err(error) = connection.client.say_to_run(key, &said).await {
        let named = said.pictures.as_ref().map_or(&[][..], PictureKeys::all);
        pictures::take_back(&connection, key, named).await;
        return Err(connection.failed(error));
    }
    let wish = match &said.wish {
        Some(asked) => asked.as_ref(),
        None => replaced.as_ref().and_then(|said| said.wish.as_ref()),
    };
    let told = Told {
        run: key,
        key: &said.key,
        pictures: &sent,
        wish,
    };
    ctx.printer.show(&told, || {
        let with = match sent.len() {
            0 => String::new(),
            1 => ", with a picture".to_owned(),
            count => format!(", with {count} pictures"),
        };
        if let Some(review) = wish.and_then(WordsWish::review) {
            let who = whose_reviewer(review);
            return format!(
                "Asked{with}. {who} looks at the work once you have the run go on: yw run resume {key}"
            );
        }
        let how = wish.map(how).unwrap_or_default();
        format!(
            "Told{with}. Run {key} hears it between two pieces of its work{how}. When its pull request waits for you, have it go on: yw run resume {key}"
        )
    });
    Ok(())
}

/// Who does the `review` that was asked for, as the beginning of a sentence.
fn whose_reviewer(review: &ReviewWish) -> String {
    match &review.agents {
        None => "The reviewer of the run".to_owned(),
        Some(ChosenAgents { profile: None }) => "The usual reviewer of its machine".to_owned(),
        Some(ChosenAgents {
            profile: Some(name),
        }) => format!("The reviewer of the profile {name}"),
    }
}

/// How the agent of a run hears words that go with `wish`, as the end of a sentence.
fn how(wish: &WordsWish) -> String {
    if let Some(back) = wish.back() {
        return once_back(back);
    }
    let session = if wish.new_session() {
        ", in a new session"
    } else {
        ""
    };
    let agents = match wish.agents() {
        None => String::new(),
        Some(ChosenAgents { profile: None }) => ", with the usual agent of its machine".to_owned(),
        Some(ChosenAgents {
            profile: Some(name),
        }) => format!(", with the agent of the profile {name}"),
    };
    format!("{session}{agents}")
}

/// Where a run is before its agent hears words that ask it to go `back`, as the end of a sentence.
fn once_back(back: GoBack) -> String {
    let place = match back.to {
        GoBackTo::After(turn) => format!("the end of turn {}", turn.get()),
        GoBackTo::Before(number) => format!("where it was before return {}", number.get()),
    };
    let files = if back.files {
        ", with the files as they were then"
    } else {
        ""
    };
    format!(", once it went back to {place}{files}")
}

/// Refuses to ask anything of a run on a server that would drop it without a word.
async fn require_sessions(connection: &Connection) -> Result<(), Failure> {
    let supported = connection.client.run_sessions_supported().await;
    if supported.map_err(|error| connection.failed(error))? {
        return Ok(());
    }
    Err(Failure::refused(
        "run_sessions_unsupported",
        "Upgrade the yw server to one that can have a run begin a new session, change its agent, be reviewed or go back to an earlier turn when you ask. Nothing was said.",
    ))
}

/// Takes back what waits for run `key`.
async fn take_back(key: &RunKey, ctx: &Context) -> Result<(), Failure> {
    let connection = ctx.connect().await?;
    let waits = waiting(&connection, key).await?.key;
    let taken_back = connection.client.take_back_from_run(key, &waits).await;
    taken_back.map_err(|error| connection.failed(error))?;
    let done = serde_json::json!({ "run": key, "taken_back": waits });
    ctx.printer
        .show(&done, || format!("Taken back. Run {key} does not hear it."));
    Ok(())
}

/// What waits for run `key`, whatever goes with it: it is only to be replaced or taken back.
async fn waiting(connection: &Connection, key: &RunKey) -> Result<SaidToRun, Failure> {
    let everything = TakesWithWords {
        pictures: true,
        wishes: WishKind::all().collect(),
    };
    let waits = connection.client.words_waiting_for(key, &everything).await;
    let waits = waits.map_err(|error| connection.failed(error))?;
    waits.ok_or_else(|| {
        Failure::refused(
            "run_words_heard",
            format!("Nothing you said to run {key} waits any more: it has heard it, or you took it back."),
        )
    })
}

/// `words` as they are said.
fn written(words: &str) -> Result<RunWords, Failure> {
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
    RunWords::parse(words).map_err(|error| Failure::config("invalid_words", format!("{error}.")))
}

/// What the run on this machine takes with words. Those that go with any other wish wait, as it would
/// otherwise work on them without it.
fn taken_here() -> TakesWithWords {
    TakesWithWords {
        pictures: true,
        wishes: wishes_done(),
    }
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
    let takes = taken_here();
    let waits = connection.client.words_waiting_for(run.key(), &takes);
    let waits = answered(connection, waits).await?;
    pictured(connection, journal, run, waits, stop).await
}

/// What waits for the `run` and it does not know, which its member can no longer change:
/// the words that [`look`] has `seen`, or those that wait in their place by now. Its pictures are copied
/// here, as [`look`] does. Words that `judge` leaves stay its member's to change: those that this machine
/// cannot do come back as [`LeftWaiting`], and those that are for somebody else as nothing.
///
/// # Errors
/// As [`look`].
pub(super) async fn take(
    connection: &Connection,
    journal: &Journal,
    run: &Run,
    mut seen: Option<SaidToRun>,
    stop: &AtomicBool,
    judge: &dyn Fn(&SaidToRun) -> Result<bool, LeftWaiting>,
) -> Result<Result<Option<SaidToRun>, LeftWaiting>, Failure> {
    let takes = taken_here();
    for _ in 0..MOST_LOOKS {
        let waits = match seen.take() {
            Some(waits) => waits,
            None => match look(connection, journal, run, stop).await? {
                Some(waits) => waits,
                None => return Ok(Ok(None)),
            },
        };
        match judge(&waits) {
            Ok(true) => {}
            Ok(false) => return Ok(Ok(None)),
            Err(left) => return Ok(Err(left)),
        }
        let taken = connection
            .client
            .take_run_words(run.key(), &takes, Some(&waits.key));
        let taken = answered(connection, taken).await?;
        if taken.is_some() {
            // A server that knows no keys gives what waits now, whatever was seen.
            let taken = pictured(connection, journal, run, taken, stop).await?;
            return Ok(Ok(taken));
        }
    }
    Ok(Ok(None))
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
pub(super) struct SaidOnServer<'a> {
    /// None once nothing more is asked, or when it cannot be.
    questions: Option<Sender<Question>>,
    thread: Option<JoinHandle<()>>,
    /// Holds true once the run ends without what is still on its way.
    leaves: watch::Sender<bool>,
    /// Keeps on this machine why words wait.
    journal: &'a Journal,
    /// Tells whether this machine can do what is asked for together with words.
    takeovers: &'a Takeovers<'a>,
    /// Those the run works in one of.
    trees: &'a Trees,
}

enum Question {
    /// What waits.
    Waiting(Asked),
    /// The words under this key, which can be done here.
    Take(SendingKey, Asked),
    /// The run wrote these down.
    WrittenDown(SendingKey),
}

/// Somebody waits for what was seen.
struct Asked {
    /// When whoever asks goes on without an answer.
    until: Instant,
    answer: SyncSender<Seen>,
}

/// What the thread found on the server.
enum Seen {
    /// Nothing waits, or nothing under the key any more.
    Nothing,
    /// The words under this key wait, and a picture of theirs is not here yet.
    OnTheWay(SendingKey),
    /// These wait and are their member's to change: they ask for something that may not be done here.
    Waits(Box<SaidToRun>),
    /// These are the run's from now on.
    Taken(Box<SaidToRun>),
}

impl<'a> SaidOnServer<'a> {
    /// What is said to `run`, whose agents find the pictures beside its `journal`, as far as the
    /// `takeovers` can give what is asked for with it, and as nothing in the run's tree of the `trees` is in
    /// its way. When it cannot be asked for at all, the run goes on without it.
    pub(super) fn to(
        connection: &Connection,
        journal: &'a Journal,
        run: &Run,
        takeovers: &'a Takeovers<'a>,
        trees: &'a Trees,
    ) -> Self {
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
            journal,
            takeovers,
            trees,
        }
    }

    /// What the thread answers to `question`; none when it does not in time.
    fn ask(&self, question: impl FnOnce(Asked) -> Question) -> Option<Seen> {
        let (answer, answered) = sync_channel(1);
        let until = Instant::now() + PATIENCE;
        let question = question(Asked { until, answer });
        self.questions.as_ref()?.send(question).ok()?;
        answered.recv_timeout(PATIENCE).ok()
    }
}

impl Words for SaidOnServer<'_> {
    /// Whether this machine can do what is asked for with the words is found out while they are still
    /// their member's to change. That can take longer than anybody waits for the thread.
    fn waiting(&self, run: &Run, sessions: Option<&RunSessions>) -> Heard {
        // Why the run left the words under this key waiting before, if it did.
        let left_for = |key: &SendingKey| {
            let put_off = sessions.and_then(RunSessions::put_off);
            put_off.filter(|left| left.key == *key).map(|left| left.why)
        };
        let seen = match self.ask(Question::Waiting) {
            // The run has them, and only the server did not hear so.
            Some(Seen::Waits(said)) if run.knows(&said.key) => return Heard::Said(*said),
            Some(Seen::Waits(said)) => {
                let judged = self
                    .takeovers
                    .takes_at_work(self.trees, &said, run, sessions);
                match judged {
                    Ok(true) => self.ask(|asked| Question::Take(said.key, asked)),
                    // It waits for a reviewer, who comes once the pull request waits for its member, or for
                    // the run to be at work that it goes back from.
                    Ok(false) => {
                        return match left_for(&said.key) {
                            Some(why) if outlasts_work(why) => Heard::Unknown,
                            Some(_) | None => Heard::Nothing,
                        };
                    }
                    Err(left) => {
                        let put_off = left.put_off.clone();
                        let is_news = sessions.is_some_and(|told| told.put_off() != Some(&put_off));
                        if is_news {
                            left.note_in(self.journal);
                        }
                        // Others are told the reason alone; the names of files are for whoever sits here.
                        if is_news && request_in(&said).is_some() {
                            println!("{}", left.into_failure(run.key()).message);
                        }
                        return Heard::PutOff(put_off);
                    }
                }
            }
            seen => seen,
        };
        match seen {
            Some(Seen::Nothing) => Heard::Nothing,
            Some(Seen::Taken(said)) => Heard::Said(*said),
            Some(Seen::OnTheWay(key)) => match left_for(&key) {
                Some(_) => Heard::Unknown,
                None => Heard::Nothing,
            },
            Some(Seen::Waits(_)) | None => Heard::Unknown,
        }
    }

    fn written_down(&self, key: &SendingKey) {
        if let Some(questions) = &self.questions
            && questions.send(Question::WrittenDown(key.clone())).is_err()
        {
            tracing::debug!("the thread that asks what is said to the run ended early");
        }
    }
}

impl Drop for SaidOnServer<'_> {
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

/// Gives whoever asked what was `seen`. They may have gone on without it, and are given it the next time.
fn hand(answer: &SyncSender<Seen>, seen: Seen) {
    if answer.send(seen).is_err() {
        tracing::debug!("whoever asked what is said to the run went on without it");
    }
}

impl Asking {
    /// Answers each question in turn, until nobody asks any more or the server turns out to keep
    /// nothing for runs.
    async fn answer(mut self, asked: &Receiver<Question>) {
        for question in asked {
            let heard = match question {
                Question::Waiting(Asked { until, answer }) => {
                    self.waiting(until).await.map(|seen| hand(&answer, seen))
                }
                Question::Take(key, Asked { until, answer }) => {
                    self.take(&key, until).await.map(|seen| hand(&answer, seen))
                }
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

    /// What waits, once all its pictures are here: until then its member can change it. Words that ask for
    /// nothing are taken from their hands at once.
    async fn waiting(&mut self, until: Instant) -> Result<Seen, Option<ClientError>> {
        if self.is_over(until) {
            return Ok(Seen::Nothing);
        }
        let takes = taken_here();
        let waits = within(self.client.words_waiting_for(&self.run, &takes)).await?;
        self.keep_only_with(waits.as_ref());
        let Some(waits) = waits else {
            return Ok(Seen::Nothing);
        };
        if !self.has_brought(&waits).await {
            return Ok(Seen::OnTheWay(waits.key));
        }
        if waits.wish.is_some() {
            return Ok(Seen::Waits(Box::new(waits)));
        }
        self.take(&waits.key, until).await
    }

    /// The words under `key`, taken from their member's hands, unless nobody waits for the answer after
    /// `until`. They may have said something else meanwhile, which the next question finds. A server that
    /// knows no keys gives that at once.
    async fn take(
        &mut self,
        key: &SendingKey,
        until: Instant,
    ) -> Result<Seen, Option<ClientError>> {
        if self.is_over(until) {
            return Ok(Seen::OnTheWay(key.clone()));
        }
        let takes = taken_here();
        let taken = self.client.take_run_words(&self.run, &takes, Some(key));
        let Some(taken) = within(taken).await? else {
            return Ok(Seen::Nothing);
        };
        self.had.extend_from_slice(taken.pictures.all());
        Ok(if self.has_brought(&taken).await {
            Seen::Taken(Box::new(taken))
        } else {
            Seen::OnTheWay(taken.key)
        })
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

#[cfg(test)]
mod tests;
