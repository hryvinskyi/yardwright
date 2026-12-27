//! `yw run listen`: carries out what the member asks of this machine in the browser. It asks the
//! server what there is to do, decides it from what the machine knows, and has a process of its own
//! do each thing, so that nothing it began ends with it.

mod attendants;
mod crews;
mod decide;
mod desk;
mod equipment;
mod openers;
mod runs;

use std::fs::{File, OpenOptions, TryLockError};
use std::io::{self, Read as _, Write as _};
use std::path::PathBuf;
use std::pin::pin;
use std::time::{Duration, SystemTime};

use futures_util::future::{Either, select};
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::watch;

use yw_client::api::{
    EndRunOrder, GivenRunAsk, GivenRunOrder, ListenRequest, RunOrderWork, TakeRunOrder,
};
use yw_client::private_file::Principal;
use yw_client::state::StateDir;
use yw_domain::ids::{ItemId, RunOrderId};
use yw_domain::repo::RepoId;
use yw_domain::run::RunReason;
use yw_domain::run::listener::RunMachine;
use yw_domain::session::CheckoutToken;
use yw_run::RunKey;

use attendants::{Aim, News};
use crews::Crews;
pub(super) use decide::Standing;
use decide::{Here, Step, is_fresh};
use desk::{Desk, Place};
use equipment::Equipment;
use openers::{TreeAim, TreeNews};

use super::lock::release_named;
use super::order::{Wanted, Word};
use super::patience::{POLL, RETRY, passing};
use super::work;
use crate::context::{Connection, Context};
use crate::failure::{Failure, Kind, sentence};
use crate::guard::checkout_key::checkout_key;

/// How long an exchange with the server may still take once the listener is to end.
const GRACE: Duration = Duration::from_secs(5);

/// Why an order that was taken has no run when the listener that took it ended.
const NOT_BEGUN: &str = "yw run listen ended before it started it.";

/// Listens in this checkout until a signal ends it, with at most `at_once` runs of its project at
/// work on this machine. The runs at work then go on.
///
/// # Errors
/// A [`Failure`] when no run could start here, whatever its agents, when another process listens in
/// this checkout, or when asking the server again would not mend its refusal.
pub async fn listen(at_once: u32, ctx: &Context) -> Result<(), Failure> {
    let work::Ready { checkout, amiss } = work::ready(ctx)?;
    let mut ctx = ctx.clone();
    ctx.cwd.clone_from(&checkout);
    let ctx = &ctx;
    // From here on a signal ends the listening in good order.
    let stop = stop_on_signals()?;
    let connection = ctx.connect().await?.forgetful();
    let seat = Seat::of(&connection, checkout, ctx)?;
    let _turn = Turn::take(&connection.state, &seat.place.token)?;
    for way in amiss {
        println!("{way}");
    }
    let token = seat.place.token.clone();
    let equipment = Equipment::of(seat.place.checkout.clone());
    let mut listener = Listener {
        ctx,
        connection: &connection,
        machine: seat.machine,
        repository: seat.repository,
        desk: Desk::new(seat.place, at_once, ctx)?,
        equipment,
        crews: Crews::default(),
        stop,
        asked: false,
        listens: false,
    };
    let ended = listener.listen().await;
    if ended.is_ok() {
        listener.tell_what_is_known().await;
    }
    if listener.asked {
        let left = connection.client.leave_run_listener(&token);
        match tokio::time::timeout(GRACE, left).await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => tracing::debug!(%error, "the server was not told of the end"),
            Err(_) => tracing::debug!("the server took too long to be told of the end"),
        }
    }
    if listener.listens {
        println!("{}", farewell(&listener.desk.at_work()));
    }
    ended
}

/// Which machine and which checkout listens.
struct Seat {
    machine: RunMachine,
    repository: RepoId,
    place: Place,
}

impl Seat {
    fn of(connection: &Connection, checkout: PathBuf, ctx: &Context) -> Result<Self, Failure> {
        let unnamed = || {
            Failure::config(
                "machine_unnamed",
                "This machine or this checkout has no name to be known by, so nothing can be asked of it from the browser; see that the state directory of yw can be written and that the machine has a host name.",
            )
        };
        let configured = connection.checkout.as_ref().ok_or_else(|| {
            Failure::config(
                "no_checkout",
                "Run yw run listen in a checkout with a .yw.toml.",
            )
        })?;
        let state = ctx.locations()?.state_dir().to_owned();
        let principal = Principal::from_env(&|name| ctx.var(name));
        let token = checkout_key(&state, &principal)
            .and_then(|key| configured.token(&key))
            .ok_or_else(unnamed)?;
        Ok(Self {
            machine: connection.machine().ok_or_else(unnamed)?,
            repository: configured.named_repo(),
            place: Place {
                checkout,
                token,
                state,
                runs: connection.state.runs().to_owned(),
                orders: connection.state.run_orders().to_owned(),
            },
        })
    }
}

/// The turn to listen in a checkout, which one process has.
struct Turn(File);

impl Turn {
    fn take(state: &StateDir, checkout: &CheckoutToken) -> Result<Self, Failure> {
        let unusable = |error: io::Error| {
            Failure::config(
                "listener_lock",
                format!("The lock of this checkout's listener cannot be used: {error}."),
            )
        };
        let path = state
            .lock_file(&format!("run-listen-{checkout}"))
            .map_err(unusable)?;
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)
            .map_err(unusable)?;
        match file.try_lock() {
            Ok(()) => {
                file.set_len(0).map_err(unusable)?;
                writeln!(file, "{}", std::process::id()).map_err(unusable)?;
                Ok(Self(file))
            }
            Err(TryLockError::WouldBlock) => {
                let mut holder = String::new();
                let by = match file.read_to_string(&mut holder) {
                    Ok(_) if !holder.trim().is_empty() => format!("process {}", holder.trim()),
                    Ok(_) | Err(_) => "another process".to_owned(),
                };
                Err(Failure::refused(
                    "already_listening",
                    format!("This checkout listens already, in {by}."),
                ))
            }
            Err(TryLockError::Error(error)) => Err(unusable(error)),
        }
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        release_named(&self.0);
    }
}

struct Listener<'a> {
    ctx: &'a Context,
    connection: &'a Connection,
    machine: RunMachine,
    repository: RepoId,
    desk: Desk,
    equipment: Equipment,
    crews: Crews,
    stop: watch::Receiver<bool>,
    /// Whether the server may know that this checkout listens.
    asked: bool,
    /// Whether it does, which was said.
    listens: bool,
}

impl Listener<'_> {
    /// Asks and does until it is told to stop.
    ///
    /// # Errors
    /// The failure that asking again would not mend.
    async fn listen(&mut self) -> Result<(), Failure> {
        while !*self.stop.borrow() {
            let pause = match self.turn().await {
                Ok(()) => POLL,
                Err(failure) => {
                    passing(failure)?;
                    RETRY
                }
            };
            let mut stop = self.stop.clone();
            let stopped = stop.wait_for(|stop| *stop);
            // Over in either way, the loop looks which it was.
            let _ = tokio::time::timeout(pause, stopped).await;
        }
        Ok(())
    }

    /// Asks once what there is to do, and does it. What the server gives no decision on keeps nothing
    /// else from being done.
    ///
    /// # Errors
    /// The failure asking again would not mend, at once; the first of the others, at the end.
    async fn turn(&mut self) -> Result<(), Failure> {
        let Some((lacks, news)) = within_grace(&self.stop, self.equipment.look()).await else {
            return Ok(());
        };
        if news {
            println!("{}", equipment::told(&lacks));
        }
        let Some((agents, news)) = within_grace(&self.stop, self.crews.look(self.ctx)).await else {
            return Ok(());
        };
        if let Some(news) = news {
            println!("{news}");
        }
        let here = self.desk.look();
        let listening = ListenRequest {
            machine: self.machine.clone(),
            repository: self.repository.clone(),
            room: here.room(),
            resting: here.resting(),
            lacks,
            agents,
        };
        self.asked = true;
        let asked = self
            .connection
            .client
            .listen_for_runs(self.desk.token(), &listening);
        let Some(given) = within_grace(&self.stop, asked).await else {
            return Ok(());
        };
        let mut given = given.map_err(|error| self.connection.failed(error))?;
        if !self.listens {
            self.listens = true;
            println!(
                "Listening on {} for {}, as {}. Start, stop and resume runs from the board; press Ctrl-C to stop listening.",
                self.machine.host, self.connection.key.project, self.connection.me.member.handle
            );
        }
        // Much may have happened here while the server was asked.
        let here = self.desk.look();
        for (run, news) in self.desk.news() {
            self.say_news(&run, &news);
        }
        self.desk.tidy();
        for (run, news) in self.desk.tree_news() {
            self.say_tree_news(&run, &news);
        }
        given.answered.extend(self.desk.unfinished_answers(&here));
        let mut undecided = None;
        for step in here.next(&given) {
            if *self.stop.borrow() {
                break;
            }
            if let Err(failure) = self.take_step(step, &given.taken).await {
                passing(failure.clone())?;
                undecided.get_or_insert(failure);
            }
        }
        for ask in &given.asks {
            if *self.stop.borrow() {
                break;
            }
            if let Err(failure) = self.show(ask, &here).await {
                passing(failure.clone())?;
                undecided.get_or_insert(failure);
            }
        }
        undecided.map_or(Ok(()), Err)
    }

    /// Answers what the member asks of a run while they look at it. What cannot be read is asked for again
    /// for as long as the member waits.
    async fn show(&mut self, ask: &GivenRunAsk, here: &Here) -> Result<(), Failure> {
        let answer = match self.desk.answer(ask, here) {
            Ok((answer, news)) => {
                if let Some(news) = news {
                    self.say_tree_news(&ask.run, &news);
                }
                answer
            }
            Err(error) => {
                tracing::debug!(%error, run = %ask.run, "what is asked of a run could not be read");
                return Ok(());
            }
        };
        let client = &self.connection.client;
        let telling = client.answer_run_ask(&ask.run, ask.id, &answer);
        let Some(told) = within_grace(&self.stop, telling).await else {
            return Ok(());
        };
        match told.map_err(|error| self.connection.failed(error)) {
            Err(failure) if is_decided(&failure) => {
                tracing::debug!(code = failure.code, "nobody waits for the answer any more");
                Ok(())
            }
            told => told,
        }
    }

    async fn take_step(&mut self, step: Step, taken: &[GivenRunOrder]) -> Result<(), Failure> {
        match step {
            Step::Tell(id) => self.tell(id).await,
            Step::Settle(id) => {
                self.desk.settle(id);
                self.tell(id).await
            }
            Step::Disown(id) => {
                let work = taken.iter().find(|order| order.id == id);
                self.disown(id, work.map(|order| &order.work)).await
            }
            Step::Forget(id) => {
                self.desk.forget(id);
                Ok(())
            }
            Step::CarryOut(order) => self.carry_out(&order).await,
            Step::Ask(run) => {
                self.attend(&run, Aim::Ask);
                Ok(())
            }
            Step::Answer(run) => {
                self.attend(&run, Aim::Answer);
                Ok(())
            }
            Step::Report(run) => {
                self.desk.report(&run, self.connection, GRACE).await;
                Ok(())
            }
        }
    }

    fn attend(&mut self, run: &RunKey, aim: Aim) {
        if let Some(news) = self.desk.attend(run, aim) {
            self.say_news(run, &news);
        }
    }

    /// Takes an order and begins its process. Without a decision of the server's nothing begins, and
    /// the next turn asks again under the same key.
    async fn carry_out(&mut self, order: &GivenRunOrder) -> Result<(), Failure> {
        let wanted = self.desk.ask(order)?;
        let take = TakeRunOrder {
            listener: self.desk.token().clone(),
            run: match &wanted {
                Wanted::Start { run, .. } => Some(run.clone()),
                Wanted::Stop { .. } | Wanted::Resume { .. } | Wanted::BringInBase { .. } => None,
            },
        };
        let asked_at = SystemTime::now();
        let taking = self.connection.client.take_run_order(order.id, &take);
        let Some(answer) = within_grace(&self.stop, taking).await else {
            return Ok(());
        };
        if let Err(error) = answer {
            let failure = self.connection.failed(error);
            if !is_decided(&failure) {
                return Err(failure);
            }
            println!("{}", self.not_done(&order.work, &failure.message));
            self.desk.forget(order.id);
            return Ok(());
        }
        if is_fresh(asked_at, SystemTime::now()) {
            if *self.stop.borrow() {
                return self.disown(order.id, Some(&order.work)).await;
            }
            self.desk.begin(order.id, &wanted);
        }
        Ok(())
    }

    /// Tells the server how an order went, once that is known, and clears it away.
    async fn tell(&mut self, id: RunOrderId) -> Result<(), Failure> {
        let Some((wanted, word)) = self.desk.word(id) else {
            return Ok(());
        };
        if self.end(id, word.reason()).await? {
            println!("{}", self.went(&wanted, &word));
            self.desk.forget(id);
        }
        Ok(())
    }

    /// Tells the server on the way out how the orders went whose processes said it: whoever asked
    /// would otherwise read that this machine said nothing. What it does not hear is told by the next
    /// listener.
    async fn tell_what_is_known(&mut self) {
        for id in self.desk.look().said() {
            if let Err(error) = self.tell(id).await {
                tracing::debug!(
                    code = error.code,
                    "the server was not told how an order went"
                );
                return;
            }
        }
    }

    /// Tells the server that nothing was begun for an order that was taken.
    async fn disown(&mut self, id: RunOrderId, work: Option<&RunOrderWork>) -> Result<(), Failure> {
        if self.end(id, RunReason::of(NOT_BEGUN)).await? {
            if let Some(work) = work {
                println!("{}", self.not_done(work, NOT_BEGUN));
            }
            self.desk.forget(id);
        }
        Ok(())
    }

    /// Ends the order on the server. Whether the server is done with it.
    async fn end(&self, id: RunOrderId, refused: Option<RunReason>) -> Result<bool, Failure> {
        let end = EndRunOrder {
            listener: self.desk.token().clone(),
            refused,
        };
        let ending = self.connection.client.end_run_order(id, &end);
        let Some(ended) = within_grace(&self.stop, ending).await else {
            return Ok(false);
        };
        match ended.map_err(|error| self.connection.failed(error)) {
            Ok(()) => Ok(true),
            // It was ended before and that answer was lost, or it is this checkout's no more.
            Err(failure) if is_decided(&failure) => {
                tracing::debug!(code = failure.code, "the server has no such order any more");
                Ok(true)
            }
            Err(failure) => Err(failure),
        }
    }

    fn say_news(&self, run: &RunKey, news: &News) {
        let went = match news {
            News::Asked => "asks you something; its question is on the item now.".to_owned(),
            News::GoesOn => "goes on with your answer.".to_owned(),
            News::Over(how) => format!("took your answer and is over: {how}."),
            News::Failed(Aim::Ask, why) => {
                format!("has a question that could not be put on the item: {why}")
            }
            News::Failed(Aim::Answer, why) => format!("does not go on with your answer: {why}"),
        };
        println!("{}run {run} {went}", of_item(self.desk.item(run)));
    }

    fn say_tree_news(&self, run: &RunKey, news: &TreeNews) {
        let left = news.left.iter().map(|path| path.display().to_string());
        let left = left.collect::<Vec<_>>().join(", ");
        let went = match (news.aim, &news.failed) {
            (TreeAim::Open, None) => "has a tree open for you.".to_owned(),
            (TreeAim::Open, Some(why)) => format!("has no tree ready for you: {why}"),
            (TreeAim::Close, None) if left.is_empty() => "has your tree removed.".to_owned(),
            (TreeAim::Close, None) => {
                format!(
                    "has your tree removed. Files of removed trees could not be deleted: {left}."
                )
            }
            (TreeAim::Clear, None) => {
                format!("has files of removed trees that could not be deleted: {left}.")
            }
            (TreeAim::Close | TreeAim::Clear, Some(why)) => format!("keeps your tree: {why}"),
        };
        println!("{}run {run} {went}", of_item(self.desk.item(run)));
    }

    fn went(&self, wanted: &Wanted, word: &Word) -> String {
        match (wanted, word.in_full()) {
            (Wanted::Start { item, .. }, Some(why)) => not_started(*item, why),
            (Wanted::Stop { run }, Some(why)) => self.not_stopped(run, why),
            (Wanted::Resume { run }, Some(why)) => self.not_resumed(run, why),
            (Wanted::BringInBase { run }, Some(why)) => self.not_brought_in(run, why),
            (Wanted::Start { item, run, .. }, None) => {
                format!("#{item}: run {run} started.")
            }
            (Wanted::Stop { run }, None) => {
                format!("{}run {run} stopped.", of_item(self.desk.item(run)))
            }
            (Wanted::Resume { run }, None) => {
                format!("{}run {run} goes on.", of_item(self.desk.item(run)))
            }
            (Wanted::BringInBase { run }, None) => {
                format!(
                    "{}run {run} brings its base in.",
                    of_item(self.desk.item(run))
                )
            }
        }
    }

    fn not_done(&self, work: &RunOrderWork, why: &str) -> String {
        match work {
            RunOrderWork::Start { item, .. } => not_started(*item, why),
            RunOrderWork::Stop { run } => self.not_stopped(run, why),
            RunOrderWork::Resume { run } => self.not_resumed(run, why),
            RunOrderWork::BringInBase { run } => self.not_brought_in(run, why),
        }
    }

    fn not_stopped(&self, run: &RunKey, why: &str) -> String {
        format!(
            "{}run {run} not stopped: {why}",
            of_item(self.desk.item(run))
        )
    }

    fn not_brought_in(&self, run: &RunKey, why: &str) -> String {
        format!(
            "{}run {run} does not bring its base in: {why}",
            of_item(self.desk.item(run))
        )
    }

    fn not_resumed(&self, run: &RunKey, why: &str) -> String {
        format!(
            "{}run {run} does not go on: {why}",
            of_item(self.desk.item(run))
        )
    }
}

/// Whether the server refused what it was asked for good, and not only for now.
fn is_decided(failure: &Failure) -> bool {
    failure.kind == Kind::Refused && passing(failure.clone()).is_err()
}

fn not_started(item: ItemId, why: &str) -> String {
    format!("#{item}: not started: {why}")
}

fn of_item(item: Option<ItemId>) -> String {
    item.map_or_else(String::new, |item| format!("#{item}: "))
}

/// The last line: which runs go on here without the listener.
fn farewell(at_work: &[(RunKey, Option<ItemId>)]) -> String {
    let runs: Vec<String> = at_work
        .iter()
        .map(|(run, item)| match item {
            Some(item) => format!("{run} of #{item}"),
            None => run.to_string(),
        })
        .collect();
    if runs.is_empty() {
        "No longer listening.".to_owned()
    } else {
        format!(
            "No longer listening. Still running here: {}.",
            runs.join(", ")
        )
    }
}

/// Set once SIGINT, SIGTERM or SIGHUP arrives.
fn stop_on_signals() -> Result<watch::Receiver<bool>, Failure> {
    let (stop, stopped) = watch::channel(false);
    for kind in [
        SignalKind::interrupt(),
        SignalKind::terminate(),
        SignalKind::hangup(),
    ] {
        let mut arrives = signal(kind).map_err(|error| {
            Failure::config(
                "no_signals",
                sentence(&format!(
                    "the signals that end yw run listen cannot be heard: {error}"
                )),
            )
        })?;
        let stop = stop.clone();
        tokio::spawn(async move {
            arrives.recv().await;
            stop.send_replace(true);
        });
    }
    Ok(stopped)
}

/// The end of `work`; none when the listener was told to stop and `work` took longer than a moment
/// after that.
async fn within_grace<T>(stop: &watch::Receiver<bool>, work: impl Future<Output = T>) -> Option<T> {
    let mut stop = stop.clone();
    let stopped = pin!(async move {
        if stop.wait_for(|stop| *stop).await.is_err() {
            // Nobody can stop it any more, so its end alone counts.
            std::future::pending::<()>().await;
        }
    });
    match select(pin!(work), stopped).await {
        Either::Left((done, _)) => Some(done),
        Either::Right(((), work)) => tokio::time::timeout(GRACE, work).await.ok(),
    }
}
