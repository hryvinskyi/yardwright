//! Starting, resuming and following runs.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use rand::RngExt as _;

use yw_client::api::{
    ClaimRequest, EvidenceRequest, HoldRecorded, HoldRequest, HoldUntil, NoteRequest,
    ReasonRequest, ReviewRequest,
};
use yw_client::git_dirs::GitDirs;
use yw_client::paths::{own_dir, plain};
use yw_client::private_file::Principal;
use yw_domain::item::{ItemKey, NoteText};
use yw_domain::radar::BranchName;
use yw_run::{
    Failure as RunFailure, Forge, ItemBrief, Limit, PrState, Questions, Run, RunKey, Spent, State,
    Step,
};
use yw_run_local::{
    Agents, Checker, Environment, GhForge, Programs, Progress, Publisher, Rounds, RunSettings,
    Trees, branch_for, choose, on_path,
};

use super::journal::{Journal, Record};
use crate::commands::check::push::{PushedTo, check_push};
use crate::commands::work::branch::{self, NamedBranch};
use crate::context::{Connection, Context};
use crate::failure::{Failure, sentence};
use crate::hosts;

/// The program a run reaches GitHub through, as the person signed in to it.
const GH: &str = "gh";

/// Starts a run of the item `key`, its claim declaring the item's areas and `areas`.
///
/// # Errors
/// A [`Failure`] when the run cannot start; one that started ends in its journal instead.
pub async fn start(key: &ItemKey, areas: Vec<String>, ctx: &Context) -> Result<(), Failure> {
    let dirs = GitDirs::around(&ctx.cwd).ok_or_else(|| {
        Failure::config(
            "no_checkout",
            "Run yw run in a checkout of the repository the item is about.",
        )
    })?;
    let checkout = dirs
        .main_work_tree()
        .unwrap_or_else(|| dirs.work_tree().to_path_buf());
    let settings = settings(&dirs)?;
    programs(&settings, ctx)?;
    let connection = ctx.connect().await?;
    let item = connection.resolve(key).await?;
    let detail = connection
        .client
        .item(item)
        .await
        .map_err(|error| connection.failed(error))?;
    let declared: BTreeSet<String> = detail
        .item
        .areas_hint
        .iter()
        .map(ToString::to_string)
        .chain(areas)
        .collect();
    let key = RunKey::parse(&format!(
        "r-{:012x}",
        rand::rng().random::<u64>() & 0xffff_ffff_ffff
    ))
    .map_err(|error| Failure::config("no_run_key", sentence(&error.to_string())))?;
    let record = Record {
        title: detail.item.title.to_string(),
        text: detail
            .context
            .as_ref()
            .map(|context| context.summary.clone())
            .unwrap_or_default(),
        checkout,
        areas: declared.into_iter().collect(),
        progress: Progress {
            run: Run::new(key.clone(), item, settings.limits),
            session: None,
            summary: String::new(),
            assumptions: Vec::new(),
        },
        told: false,
        hold: None,
    };
    let journal = Journal::of(connection.state.runs(), &key, principal(ctx));
    journal
        .write(&record)
        .map_err(|error| unwritable(&key, &error))?;
    journal.note(&format!("started for #{item}"));
    println!("Run {key} of #{item} started; yw run log {key} shows what it does.");
    drive(&connection, &journal, record, &settings, ctx).await
}

/// Goes on with the run `key` where it stopped.
///
/// # Errors
/// A [`Failure`] when there is no such run, or it cannot go on.
pub async fn resume(key: &RunKey, ctx: &Context) -> Result<(), Failure> {
    let connection = ctx.connect().await?;
    let journal = Journal::of(connection.state.runs(), key, principal(ctx));
    let record = read(&journal, key)?;
    let state = record.progress.run.state();
    if let (State::WaitingForAnswer(_), true) = (state, record.told) {
        println!("Run {key} waits for your answer. {}", how_to_answer(key));
        return Ok(());
    }
    if !state.is_working() && record.told {
        println!(
            "Run {key} is {}: there is nothing to go on with.",
            state.name()
        );
        return Ok(());
    }
    let dirs = GitDirs::at(&record.checkout).ok_or_else(|| {
        Failure::config(
            "no_checkout",
            format!(
                "The checkout of run {key}, {}, is gone.",
                record.checkout.display()
            ),
        )
    })?;
    let settings = settings(&dirs)?;
    journal.note("resumed");
    drive(&connection, &journal, record, &settings, ctx).await
}

/// Lists the runs on this machine, and settles each whose pull request was merged or closed.
///
/// # Errors
/// A [`Failure`] when the server cannot be reached.
pub async fn status(ctx: &Context) -> Result<(), Failure> {
    let connection = ctx.connect().await?;
    let journals = Journal::all(connection.state.runs(), &principal(ctx));
    if journals.is_empty() {
        println!("No runs on this machine.");
        return Ok(());
    }
    for journal in journals {
        let mut record = match journal.read() {
            Ok(record) => record,
            Err(error) => {
                tracing::debug!(error = %error, "a run's journal could not be read");
                continue;
            }
        };
        if let State::WaitingForPerson(pull_request) = record.progress.run.state().clone() {
            let forge = GhForge::new(Path::new(GH), &record.checkout);
            match forge.state(&pull_request) {
                Ok(PrState::Open) => {}
                Ok(PrState::Merged) => {
                    let evidence = EvidenceRequest {
                        evidence: evidence(&record, &pull_request.to_string()),
                    };
                    let finished = connection.client.finish(record.item(), &evidence).await;
                    if let Err(error) = finished {
                        let failure = connection.failed(error);
                        println!(
                            "{} could not be completed: {}",
                            record.item(),
                            failure.message
                        );
                        continue;
                    }
                    record.progress.run = settle(&record.progress.run, Step::Merged);
                    journal.note(&format!("{pull_request} merged; #{} done", record.item()));
                }
                Ok(PrState::Closed) => {
                    if let Err(error) = connection.client.release(record.item()).await {
                        tracing::debug!(error = %error, "a closed run's claim could not be released");
                    }
                    record.progress.run = settle(&record.progress.run, Step::Closed);
                    journal.note(&format!("{pull_request} closed without a merge"));
                }
                Err(error) => journal.note(&format!("{pull_request} could not be read: {error}")),
            }
            if let Err(error) = journal.write(&record) {
                tracing::debug!(error = %error, "a run's journal could not be written");
            }
        }
        println!("{}", line(&record));
    }
    Ok(())
}

/// Prints the log of the run `key`.
///
/// # Errors
/// A [`Failure`] when there is no such run.
pub fn log(key: &RunKey, ctx: &Context) -> Result<(), Failure> {
    let locations = ctx.locations()?;
    let runs = Journal::all_under(locations.state_dir(), key, principal(ctx));
    let text = runs
        .iter()
        .find_map(|journal| journal.log().ok())
        .ok_or_else(|| no_run(key))?;
    print!("{text}");
    Ok(())
}

/// Stops a run: the process at its work is asked to end it, or, with none at it, it is ended here.
///
/// # Errors
/// A [`Failure`] when the server cannot be reached, the run does not exist, or its process cannot
/// be asked.
pub async fn stop(key: &RunKey, ctx: &Context) -> Result<(), Failure> {
    let connection = ctx.connect().await?;
    let journal = Journal::of(connection.state.runs(), key, principal(ctx));
    let mut record = read(&journal, key)?;
    let state = record.progress.run.state().clone();
    if !state.is_open() && record.told {
        println!("Run {key} is {}: there is nothing to stop.", state.name());
        return Ok(());
    }
    if let Some(process) = journal.driver() {
        return ask_to_stop(key, &journal, process).await;
    }
    let _driving = journal
        .drive()
        .map_err(|error| unwritable(key, &error))?
        .ok_or_else(|| driven(key, journal.driver()))?;
    journal.note("stopped with no process at its work");
    if state.is_open() {
        record.progress.run = settle(&record.progress.run, Step::Stopped);
        record.told = false;
        save(&journal, &record);
    }
    let trees = Trees::new(&record.checkout, &runs_root(&record.checkout));
    tell(&connection, &trees, &journal, &mut record).await;
    save(&journal, &record);
    println!("{}", line(&record));
    Ok(())
}

/// How long `yw run stop` waits, beyond the grace an agent has, for the process at a run's work to
/// end it.
const STOP_WAIT: Duration = Duration::from_secs(30);

/// Asks `process`, at the run's work, to stop it, and waits for it to.
async fn ask_to_stop(key: &RunKey, journal: &Journal, process: u32) -> Result<(), Failure> {
    use nix::sys::signal::{Signal, kill};
    use nix::unistd::Pid;
    let pid = i32::try_from(process).map_err(|_| driven(key, Some(process)))?;
    kill(Pid::from_raw(pid), Signal::SIGTERM).map_err(|error| {
        Failure::config(
            "unstoppable_run",
            sentence(&format!(
                "process {process} at the work of run {key} cannot be asked to stop it: {error}"
            )),
        )
    })?;
    journal.note(&format!("process {process} was asked to stop it"));
    let deadline = Instant::now() + Agents::GRACE + STOP_WAIT;
    while Instant::now() < deadline {
        if let Ok(Some(_ended)) = journal.drive() {
            let record = read(journal, key)?;
            println!("{}", line(&record));
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    println!(
        "Run {key} was asked to stop; process {process} has not ended it yet. yw run status shows when it has."
    );
    Ok(())
}

/// A flag raised by the signals that would end the process. Another of them changes nothing: the
/// run still ends its agent or check before the process ends, so none is left at work in its tree.
fn stop_on_signals() -> Arc<AtomicBool> {
    use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
    use signal_hook::flag;
    let stop = Arc::new(AtomicBool::new(false));
    for signal in [SIGTERM, SIGINT, SIGHUP] {
        if let Err(error) = flag::register(signal, Arc::clone(&stop)) {
            tracing::debug!(error = %error, "a signal that stops a run could not be caught");
        }
    }
    stop
}

/// Does the run's work from its state on, writing it down after each piece, and tells the server
/// how it ended.
async fn drive(
    connection: &Connection,
    journal: &Journal,
    mut record: Record,
    settings: &RunSettings,
    ctx: &Context,
) -> Result<(), Failure> {
    let key = record.progress.run.key().clone();
    let _driving = journal
        .drive()
        .map_err(|error| unwritable(&key, &error))?
        .ok_or_else(|| driven(&key, journal.driver()))?;
    let stop = stop_on_signals();
    let trees = Trees::new(&record.checkout, &runs_root(&record.checkout));
    if *record.progress.run.state() == State::Preparing {
        let step = prepare(connection, &trees, &record, settings, ctx).await;
        record.progress.run = settle(&record.progress.run, step);
        save(journal, &record);
    }
    if record.progress.run.state().is_working() {
        let Programs {
            implementer,
            reviewer,
        } = programs(settings, ctx)?;
        let own = |name: &str| ctx.var(name).map(OsString::from);
        let agents = Agents::new(
            Environment::new(&own, &settings.variables),
            Agents::GRACE,
            Arc::clone(&stop),
        );
        let checker = Checker::new(
            Environment::new(&own, &settings.variables),
            Agents::GRACE,
            Arc::clone(&stop),
        );
        let forge = GhForge::new(Path::new(GH), &record.checkout);
        let publisher = Publisher::new(&trees, &forge);
        let records = journal.records();
        let rounds = Rounds {
            agents: &agents,
            checker: &checker,
            trees: &trees,
            publisher: &publisher,
            implementer,
            reviewer,
            settings,
            records: &records,
            stop: &stop,
        };
        let (title, text) = (record.title.clone(), record.text.clone());
        let item = ItemBrief {
            id: record.item(),
            title: &title,
            text: &text,
        };
        let progress = record.progress.clone();
        // The rounds wait on processes for as long as the run's time; nothing else runs meanwhile.
        record.progress = rounds.work(&item, progress, &mut |progress| {
            record.progress = progress.clone();
            save(journal, &record);
        });
    }
    if !record.told {
        tell(connection, &trees, journal, &mut record).await;
        save(journal, &record);
    }
    println!("{}", line(&record));
    if let State::WaitingForAnswer(questions) = record.progress.run.state() {
        print!("{}", numbered(questions));
        println!("{}", how_to_answer(&key));
    }
    Ok(())
}

/// Answers what run `key`'s agent asked, in `answer` (`-` reads it from standard input), and goes
/// on with the run.
///
/// # Errors
/// A [`Failure`] when the run asks nothing, the answer is empty or too long, or the server cannot
/// be reached.
pub async fn answer(key: &RunKey, answer: String, ctx: &Context) -> Result<(), Failure> {
    let answer = if answer == "-" {
        let mut text = String::new();
        std::io::Read::read_to_string(&mut std::io::stdin().lock(), &mut text).map_err(|_| {
            Failure::config(
                "no_answer",
                "The answer could not be read from standard input.",
            )
        })?;
        text
    } else {
        answer
    };
    let answer = answer.trim().to_owned();
    let note = NoteText::parse(&format!("Answer to run {key}:\n{answer}")).map_err(|_| {
        Failure::config(
            "invalid_answer",
            format!(
                "An answer is 1 to {} characters.",
                NoteText::LONGEST - "Answer to run :\n".len() - key.as_str().len()
            ),
        )
    })?;
    let connection = ctx.connect().await?;
    let journal = Journal::of(connection.state.runs(), key, principal(ctx));
    let mut record = read(&journal, key)?;
    if !matches!(record.progress.run.state(), State::WaitingForAnswer(_)) {
        return Err(Failure::refused(
            "nothing_asked",
            format!(
                "Run {key} asks nothing: it is {}.",
                record.progress.run.state().name().replace('_', " ")
            ),
        ));
    }
    if journal.driver().is_some() {
        return Err(driven(key, journal.driver()));
    }
    let dirs = GitDirs::at(&record.checkout).ok_or_else(|| {
        Failure::config(
            "no_checkout",
            format!(
                "The checkout of run {key}, {}, is gone.",
                record.checkout.display()
            ),
        )
    })?;
    let settings = settings(&dirs)?;
    let item = record.item();
    connection
        .client
        .note(
            item,
            &NoteRequest {
                text: note.as_str().to_owned(),
                publish: false,
            },
        )
        .await
        .map_err(|error| connection.failed(error))?;
    if let Some(hold) = record.hold {
        let lifted = connection
            .client
            .lift(
                item,
                hold,
                &ReasonRequest {
                    reason: format!("Run {key} was answered"),
                },
            )
            .await;
        if let Err(error) = lifted {
            journal.note(&format!(
                "its hold could not be lifted: {}",
                connection.failed(error).message
            ));
        }
    }
    record.hold = None;
    let step = match claim(&connection, &record).await {
        Ok(()) => Step::Answered(answer),
        Err(failure) => broken(format!(
            "the item could not be claimed again: {}",
            failure.message
        )),
    };
    record.progress.run = settle(&record.progress.run, step);
    record.told = false;
    save(&journal, &record);
    drive(&connection, &journal, record, &settings, ctx).await
}

/// The command that answers run `key`.
fn how_to_answer(key: &RunKey) -> String {
    format!(
        "Answer with yw run answer {key} \"<your answer>\", or stop the run with yw run stop {key}."
    )
}

/// `questions`, one numbered line each.
fn numbered(questions: &Questions) -> String {
    questions
        .all()
        .iter()
        .enumerate()
        .fold(String::new(), |mut text, (at, question)| {
            let _ = writeln!(text, "{}. {question}", at + 1);
            text
        })
}

/// The run's tree, a branch the member may push, and its claim; the step that says how that went.
async fn prepare(
    connection: &Connection,
    trees: &Trees,
    record: &Record,
    settings: &RunSettings,
    ctx: &Context,
) -> Step {
    let run = &record.progress.run;
    let made = branch_for(
        &connection.me.member.handle,
        &run.item().to_string(),
        &record.title,
    )
    .and_then(|branch| trees.make(run.key(), &branch, &settings.base));
    let place = match made {
        Ok(place) => place,
        Err(error) => return broken(format!("its tree could not be made: {error}")),
    };
    // The push of a run runs no hook among its tree's files, so yw's own check of the push is
    // made here, before anything is claimed.
    let push = format!(
        "refs/heads/{0} {1} refs/heads/{0} {1}\n",
        place.branch,
        "0".repeat(40)
    );
    let remote = match trees.remote_of(&settings.base) {
        Ok(remote) => remote,
        Err(error) => return broken(format!("its remote could not be found: {error}")),
    };
    let to = PushedTo {
        remote: Some(&remote),
        url: None,
    };
    if let Err(refusal) = check_push(&push, to, ctx).await {
        if let Err(error) = trees.remove(&place.tree) {
            tracing::debug!(error = %error, "a refused run's tree could not be removed");
        }
        return broken(format!("its branch cannot be pushed: {}", refusal.message));
    }
    match claim_on(connection, record, &place.branch).await {
        Ok(_) => Step::Prepared(place),
        Err(failure) => {
            if let Err(error) = trees.remove(&place.tree) {
                tracing::debug!(error = %error, "an unclaimed run's tree could not be removed");
            }
            broken(format!(
                "the item could not be claimed: {}",
                failure.message
            ))
        }
    }
}

/// Claims the run's item, or claims it again, with its areas and the branch of its tree.
async fn claim(connection: &Connection, record: &Record) -> Result<(), Failure> {
    let Some(place) = record.progress.run.workplace() else {
        return Err(Failure::config(
            "no_workplace",
            "the run has no tree to claim the item for",
        ));
    };
    claim_on(connection, record, &place.branch).await
}

/// Claims the run's item with its areas and `branch`.
async fn claim_on(
    connection: &Connection,
    record: &Record,
    branch: &BranchName,
) -> Result<(), Failure> {
    let named = NamedBranch::parse(branch.as_str())
        .map_err(|error| Failure::config("invalid_branch", error.to_string()))?;
    let branches = branch::branches(&[named], connection, &connection.me)?;
    let session = connection.session().await?;
    connection
        .client
        .claim(
            record.item(),
            &ClaimRequest {
                session_id: session,
                areas: record.areas.clone(),
                wide: None,
                kind: None,
                branches,
            },
        )
        .await
        .map(|_| ())
        .map_err(|error| connection.failed(error))
}

/// Puts the agent's questions on the item, as a note, and holds the item for a person meanwhile,
/// so that it leaves everybody's ready list. The claim and the tree stay.
async fn ask(
    connection: &Connection,
    journal: &Journal,
    record: &mut Record,
    questions: &Questions,
) -> Result<(), Failure> {
    let run = &record.progress.run;
    let (key, item) = (run.key().clone(), run.item());
    if record.hold.is_none() {
        let text = format!(
            "Run {key} asks:\n{}\nAnswer with: yw run answer {key} \"<your answer>\"",
            numbered(questions)
        );
        connection
            .client
            .note(
                item,
                &NoteRequest {
                    text,
                    publish: false,
                },
            )
            .await
            .map_err(|error| connection.failed(error))?;
        let held = connection
            .client
            .hold(
                item,
                &HoldRequest {
                    until: HoldUntil::NeedsPerson {},
                    text: format!("Run {key} waits for the answers to its questions in a note"),
                },
            )
            .await
            .map_err(|error| connection.failed(error))?;
        if let HoldRecorded::Hold { hold, .. } = held {
            record.hold = Some(hold.id);
            save(journal, record);
        }
    }
    Ok(())
}

/// Tells the server how the run's work ended, and lets its tree go, keeping its branch.
async fn tell(connection: &Connection, trees: &Trees, journal: &Journal, record: &mut Record) {
    let run = &record.progress.run;
    let item = run.item();
    let told = match run.state().clone() {
        State::WaitingForAnswer(questions) => {
            match ask(connection, journal, record, &questions).await {
                Ok(()) => record.told = true,
                Err(failure) => journal.note(&format!(
                    "the questions could not be put on the item: {}",
                    failure.message
                )),
            }
            return;
        }
        State::WaitingForPerson(pull_request) => {
            let request = ReviewRequest {
                pr: pull_request.clone(),
                more: false,
                head: run.workplace().map(|place| place.branch.clone()),
            };
            connection.client.review(item, &request).await.map(|_| ())
        }
        State::Failed(_) | State::Stopped => {
            if let Some(place) = run.workplace()
                && let Err(error) = trees.commit(&place.tree, "Work left when the run ended")
            {
                journal.note(&format!("the work left could not be committed: {error}"));
            }
            if let Some(hold) = record.hold {
                let reason = ReasonRequest {
                    reason: format!("Run {} ended", run.key().as_str()),
                };
                match connection.client.lift(item, hold, &reason).await {
                    Ok(_) => record.hold = None,
                    Err(error) => journal.note(&format!(
                        "its hold could not be lifted: {}",
                        connection.failed(error).message
                    )),
                }
            }
            connection.client.release(item).await.map(|_| ())
        }
        _ => return,
    };
    match told {
        Ok(()) => record.told = true,
        Err(error) => {
            let failure = connection.failed(error);
            if run.workplace().is_none() {
                record.told = true;
            }
            journal.note(&format!(
                "the server could not be told: {}",
                failure.message
            ));
            return;
        }
    }
    if let Some(place) = run.workplace()
        && let Err(error) = trees.remove(&place.tree)
    {
        journal.note(&format!("its tree could not be removed: {error}"));
    }
}

/// The run after `step`; a step its state cannot take ends it.
fn settle(run: &Run, step: Step) -> Run {
    match run.after(step, Spent::default()) {
        Ok(next) => next,
        Err(refused) => run
            .after(
                Step::Failed(RunFailure::Broken(refused.to_string())),
                Spent::default(),
            )
            .unwrap_or_else(|_| run.clone()),
    }
}

fn broken(why: String) -> Step {
    Step::Failed(RunFailure::Broken(why))
}

/// Writes the run down and notes its state; a journal that cannot be written loses the step, and
/// the run is picked up again from the one before.
fn save(journal: &Journal, record: &Record) {
    if let Err(error) = journal.write(record) {
        tracing::debug!(error = %error, "a run's journal could not be written");
    }
    journal.note(&describe(record.progress.run.state()));
}

/// The repository's settings for runs.
fn settings(dirs: &GitDirs) -> Result<RunSettings, Failure> {
    let path = own_dir(&plain(dirs.common_dir())).join(RunSettings::FILE);
    let text = fs::read_to_string(&path).map_err(|_| {
        Failure::config(
            "no_run_settings",
            format!(
                "{} does not exist. Name at least the check that says whether the work holds:\n\n\
                 [[run.checks]]\nname = \"tests\"\ncommand = \"cargo test\"",
                path.display()
            ),
        )
    })?;
    RunSettings::parse(&text).map_err(|error| {
        Failure::config(
            "invalid_run_settings",
            format!("{} is not valid: {error}", path.display()),
        )
    })
}

/// The programs a run of the repository works with, among those installed on the path.
fn programs(settings: &RunSettings, ctx: &Context) -> Result<Programs<'static>, Failure> {
    let path = ctx.var("PATH").map(OsString::from);
    choose(
        &hosts::AGENT_PROGRAMS,
        &hosts::REFUSED_AGENT_PROGRAMS,
        settings.implementer.as_deref(),
        settings.reviewer.as_deref(),
        &|command| on_path(path.as_deref(), command),
    )
    .map_err(|error| Failure::config("no_agent_program", sentence(&error.to_string())))
}

/// Where the trees of a checkout's runs lie: beside it, as `<checkout>-runs`.
fn runs_root(checkout: &Path) -> PathBuf {
    let mut name = checkout
        .file_name()
        .map(std::ffi::OsStr::to_os_string)
        .unwrap_or_default();
    name.push("-runs");
    checkout.with_file_name(name)
}

/// What the item is told when its pull request merged.
fn evidence(record: &Record, pull_request: &str) -> String {
    let run = &record.progress.run;
    let mut text = format!(
        "Merged {pull_request}, made by yw run {}.",
        run.key().as_str()
    );
    if let Some(checks) = run.checks() {
        let names: Vec<&str> = checks
            .all()
            .iter()
            .map(|check| check.name.as_str())
            .collect();
        let _ = write!(text, " The checks {} passed on it,", names.join(", "));
        text.push_str(" and a reviewer that did not write it approved it.");
    }
    text
}

/// One line for the run: its key, its item, where it stands, what it took.
fn line(record: &Record) -> String {
    let run = &record.progress.run;
    let minutes = run.spent().worked().whole_minutes();
    let cost = run.spent().cost().map_or_else(
        || "cost unknown".to_owned(),
        |cost| {
            format!(
                "${}.{:02}",
                cost.micros() / 1_000_000,
                cost.micros() % 1_000_000 / 10_000
            )
        },
    );
    format!(
        "{}  #{}  {}  {minutes} min, {cost}",
        run.key().as_str(),
        run.item(),
        describe(run.state())
    )
}

/// Where a run stands, as a person reads it.
fn describe(state: &State) -> String {
    match state {
        State::WaitingForPerson(pull_request) => format!("waits for you on {pull_request}"),
        State::WaitingForAnswer(questions) => match questions.all().len() {
            1 => "waits for your answer to its question".to_owned(),
            many => format!("waits for your answer to its {many} questions"),
        },
        State::Merged(pull_request) => format!("merged as {pull_request}"),
        State::Rejected(pull_request) => format!("{pull_request} was closed without a merge"),
        State::Failed(RunFailure::Limit(Limit::Time)) => "failed: its time was up".to_owned(),
        State::Failed(RunFailure::Limit(Limit::Budget)) => {
            "failed: its budget was spent".to_owned()
        }
        State::Failed(RunFailure::NoRoundsLeft) => {
            "failed: the work was still sent back when its fix rounds were spent".to_owned()
        }
        State::Failed(RunFailure::ReviewerChangedTheWork) => {
            "failed: the reviewer changed the work".to_owned()
        }
        State::Failed(RunFailure::Broken(why)) => format!("failed: {why}"),
        other => other.name().replace('_', " "),
    }
}

fn read(journal: &Journal, key: &RunKey) -> Result<Record, Failure> {
    journal.read().map_err(|error| match error.kind() {
        std::io::ErrorKind::NotFound => no_run(key),
        _ => Failure::config(
            "unreadable_run",
            sentence(&format!("run {} cannot be read: {error}", key.as_str())),
        ),
    })
}

fn driven(key: &RunKey, process: Option<u32>) -> Failure {
    let by = process.map_or_else(
        || "another process".to_owned(),
        |id| format!("process {id}"),
    );
    Failure::refused(
        "run_at_work",
        format!("Run {key} is at work in {by}; yw run stop {key} stops it."),
    )
}

fn no_run(key: &RunKey) -> Failure {
    Failure::config(
        "no_such_run",
        format!(
            "There is no run {} on this machine; yw run status lists them.",
            key.as_str()
        ),
    )
}

fn unwritable(key: &RunKey, error: &std::io::Error) -> Failure {
    Failure::config(
        "unwritable_run",
        sentence(&format!(
            "run {} cannot be written down: {error}",
            key.as_str()
        )),
    )
}

fn principal(ctx: &Context) -> Principal {
    Principal::from_env(&|name| ctx.var(name))
}
