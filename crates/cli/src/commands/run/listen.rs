//! `yw run listen`: carries out what the member asks of this machine in the browser. It asks the
//! server what there is to do, decides it from what the machine knows, and has a process of its own
//! do each thing, so that nothing it began ends with it.

mod attendants;
mod crews;
mod decide;
mod deletions;
mod desk;
mod equipment;
mod heard;
mod openers;
mod preparing;
mod runs;
mod screen;
mod sealed_asks;
mod turn;
mod words;

use std::path::PathBuf;
use std::pin::pin;
use std::time::{Duration, SystemTime};

use futures_util::future::{Either, select};
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::watch;

use yw_client::ClientError;
use yw_client::api::{
    EndRunOrder, GivenRunAsk, GivenRunOrder, GivenSetupAsk, ListenRequest, RunOrderWork,
    TakeRunOrder,
};
use yw_client::private_file::Principal;
use yw_domain::ids::RunOrderId;
use yw_domain::repo::RepoId;
use yw_domain::run::RunReason;
use yw_domain::run::listener::RunMachine;
use yw_domain::run::setup::SetupWant;
use yw_run::RunKey;

use attendants::Aim;
use crews::Crews;
pub(super) use decide::Standing;
use decide::{Here, Step};
use desk::{AtHand, Desk, Place};
use equipment::Equipment;
pub(super) use runs::{standing, written};
use screen::{StandardOutput, for_a_person};
use sealed_asks::SealedAsks;
use turn::Turn;
use words::farewell;

use super::closed::ENDS;
use super::order::Wanted;
use super::patience::{POLL, RETRY, passing};
use super::work;
use crate::commands::candidate::asked;
use crate::commands::fresh::is_fresh;
use crate::context::{Connection, Context};
use crate::failure::{Failure, Kind, sentence};
use crate::guard::checkout_key::checkout_key;

/// How long an exchange with the server may still take once the listener is to end.
const GRACE: Duration = Duration::from_secs(5);

/// Why an order that was taken has no run when the listener that took it ended.
const NOT_BEGUN: &str = "yw run listen ended before it started it.";

/// Listens in this checkout until a signal or its member in the browser ends it, with at most `at_once`
/// runs of its project at work on this machine. The runs at work then go on. With `takes_commands` it
/// shows a code, and what is sealed with that in the browser reads the commands that runs execute here.
///
/// # Errors
/// A [`Failure`] when no run could start here, whatever its agents, unless all that is missing is run
/// settings and the browser can give them; when another process listens in this checkout, when there is no
/// terminal to show the code in, or when asking the server again would not mend its refusal.
pub async fn listen(at_once: u32, takes_commands: bool, ctx: &Context) -> Result<(), Failure> {
    if takes_commands {
        for_a_person(&StandardOutput)?;
    }
    let work::Ready { checkout, amiss } = work::ready(takes_commands, ctx)?;
    let mut ctx = ctx.clone();
    ctx.cwd.clone_from(&checkout);
    let ctx = &ctx;
    // From here on a signal ends the listening in good order.
    let (stops, stop) = watch::channel(false);
    stop_on_signals(&stops)?;
    let connection = ctx.connect().await?.forgetful();
    let seat = Seat::of(&connection, checkout, ctx)?;
    let _turn = Turn::take(&connection.state, &seat.place.token)?;
    for way in amiss {
        println!("{way}");
    }
    let token = seat.place.token.clone();
    let equipment = Equipment::of(seat.place.checkout.clone());
    let sealed_asks = takes_commands
        .then(|| SealedAsks::drawn(&token))
        .transpose()?;
    let mut listener = Listener {
        ctx,
        connection: &connection,
        machine: seat.machine,
        repository: seat.repository,
        desk: Desk::new(seat.place, at_once, ctx)?,
        equipment,
        crews: Crews::new(takes_commands),
        sealed_asks,
        stops,
        stop,
        asked: false,
        listens: false,
        ends: false,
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
        let others = asked::at_work(ctx);
        println!("{}", farewell(&listener.desk.at_work(), &others));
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

struct Listener<'a> {
    ctx: &'a Context,
    connection: &'a Connection,
    machine: RunMachine,
    repository: RepoId,
    desk: Desk,
    equipment: Equipment,
    crews: Crews,
    /// What it is asked about its commands; `None` when it takes none from the browser.
    sealed_asks: Option<SealedAsks>,
    /// Ends it, as a signal does.
    stops: watch::Sender<bool>,
    stop: watch::Receiver<bool>,
    /// Whether the server may know that this checkout listens.
    asked: bool,
    /// Whether it does, which was said.
    listens: bool,
    /// Whether the project is to be deleted, which was said.
    ends: bool,
}

impl Listener<'_> {
    /// Asks and does until it is told to stop. A project that is to be deleted may be kept, so it is
    /// asked about for as long as it is there.
    ///
    /// # Errors
    /// The failure that asking again would not mend.
    async fn listen(&mut self) -> Result<(), Failure> {
        while !*self.stop.borrow() {
            let pause = match self.turn().await {
                Ok(()) => POLL,
                Err(failure) if failure.code == ENDS => {
                    if !self.ends {
                        self.ends = true;
                        println!(
                            "{} This checkout goes on asking, and listens again if the project is kept.",
                            failure.message
                        );
                    }
                    RETRY
                }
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
        let Some(told) = within_grace(&self.stop, self.crews.look(self.ctx)).await else {
            return Ok(());
        };
        for news in told.news {
            println!("{news}");
        }
        let here = self.desk.look();
        let listening = ListenRequest {
            machine: self.machine.clone(),
            repository: self.repository.clone(),
            room: here.room(),
            resting: here.resting(),
            lacks,
            agents: told.agents,
            pipelines: told.pipelines,
            answer_only: told.answer_only,
            shows_setup: true,
            takes_commands: self.sealed_asks.is_some(),
            names_files: true,
            begins_from: true,
            ends_and_checks: true,
            keeps_candidates: true,
        };
        self.asked = true;
        let asked_at = SystemTime::now();
        let asked = self
            .connection
            .client
            .listen_for_runs(self.desk.token(), &listening);
        let Some(given) = within_grace(&self.stop, asked).await else {
            return Ok(());
        };
        let mut given = given.map_err(|error| self.connection.failed(error))?;
        if self.ends {
            self.ends = false;
            println!("This checkout listens again.");
        }
        if !self.listens {
            self.listens = true;
            println!(
                "Listening on {} for {}, as {}. Start, stop and resume runs from the board; press Ctrl-C to stop listening.",
                self.machine.host, self.connection.key.project, self.connection.me.member.handle
            );
            if let Some(asks) = &self.sealed_asks {
                asks.show_code();
            }
        }
        // Much may have happened here while the server was asked.
        let here = self.desk.look();
        let is_end = |ask: &GivenSetupAsk| ask.want == SetupWant::End;
        if let Some(ask) = given.setup_asks.iter().position(is_end) {
            // Nothing else is begun, and it ends whether or not the browser hears of it.
            let told = self
                .set_up(given.setup_asks.swap_remove(ask), asked_at, &here)
                .await;
            self.stops.send_replace(true);
            return told;
        }
        for (run, news) in self.desk.news() {
            self.say_news(&run, &news);
        }
        self.desk.tidy();
        for (run, news) in self.desk.tree_news() {
            self.say_tree_news(&run, &news);
        }
        for (run, news) in self.desk.deletion_news() {
            self.say_deletion_news(&run, &news);
        }
        if let Some(news) = self.desk.pool_news() {
            println!("{news}");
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
        for ask in given.setup_asks {
            if *self.stop.borrow() {
                break;
            }
            if let Err(failure) = self.set_up(ask, asked_at, &here).await {
                passing(failure.clone())?;
                undecided.get_or_insert(failure);
            }
        }
        undecided.map_or(Ok(()), Err)
    }

    /// Answers what the member asks of a run while they look at it. What cannot be read is asked for again
    /// for as long as the member waits.
    async fn show(&mut self, ask: &GivenRunAsk, here: &Here) -> Result<(), Failure> {
        let answer = match self.desk.answer(ask, here).await {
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
        self.answered(client.answer_run_ask(&ask.run, ask.id, &answer))
            .await
    }

    /// Answers what the member asks of this checkout: how runs work here, to have them work in another way,
    /// the names of its files, or to listen no more. Asked for again as the answer was lost, a change is made
    /// once. The server was asked for the ask at `asked_at`.
    async fn set_up(
        &mut self,
        ask: GivenSetupAsk,
        asked_at: SystemTime,
        here: &Here,
    ) -> Result<(), Failure> {
        let at_hand = AtHand {
            here,
            proven: &self.crews.proven(),
            connection: self.connection,
            ctx: self.ctx,
            stop: &self.stop,
            asked_at,
        };
        let asks = self.sealed_asks.as_mut();
        let told = self.desk.setup(ask.want, asks, at_hand).await;
        if let Some(news) = told.news {
            println!("{news}");
        }
        let Some(answer) = told.answer else {
            return Ok(());
        };
        let client = &self.connection.client;
        self.answered(client.answer_setup_ask(self.desk.token(), ask.id, &answer))
            .await
    }

    /// Waits until the server has the answer to something that was asked, or wants it no more.
    async fn answered(
        &self,
        telling: impl Future<Output = Result<(), ClientError>>,
    ) -> Result<(), Failure> {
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
                Wanted::Stop { .. }
                | Wanted::Resume { .. }
                | Wanted::BringInBase { .. }
                | Wanted::Publish { .. }
                | Wanted::Retarget { .. }
                | Wanted::GoOnFrom { .. } => None,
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
}

/// Whether the server refused what it was asked for good, and not only for now.
fn is_decided(failure: &Failure) -> bool {
    failure.kind == Kind::Refused && passing(failure.clone()).is_err()
}

/// Sets `stop` once SIGINT, SIGTERM or SIGHUP arrives.
fn stop_on_signals(stop: &watch::Sender<bool>) -> Result<(), Failure> {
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
    Ok(())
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
