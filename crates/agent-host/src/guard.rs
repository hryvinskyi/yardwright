//! The guard: one use case for every host. It reads a host's event through the host's adapter,
//! decides from what this machine remembers and, only when that cannot answer, from the server,
//! and hands the adapter a neutral outcome to render.
//!
//! What it holds to, whatever the host:
//! - **Failure is never a verdict.** A configuration that cannot be used, an unreadable input, an
//!   unknown host or event, a server that cannot be reached: each becomes no objection with a
//!   one-line notice. Only the server's own refusal of an edit denies.
//! - **No upkeep is waited for.** Heartbeats, refreshed caches and the claims of what is to be
//!   delivered are made in the background and used from the next event on. The only calls a hook
//!   waits for are the verdict on a path the cache cannot answer (a governed path in an area the
//!   member is not known to hold) and the state of the slots a shell command needs.
//! - **A command line never leaves the machine.** It is split and judged here; the server is asked
//!   only where the slots it touches stand.
//! - **What is delivered between tool calls** reaches the main thread only, of a host that carries
//!   it, at most once a minute, never twice and never a member's own message.
//! - **An edit let through without asking is recorded for the next heartbeat.** Its area when
//!   what this machine knows of the member's holds answered it, or that it lay outside every area
//!   when no area governs its path; never the path. The heartbeat carries the record, so the claims
//!   the edits were made under stay live. An edit the server checked is not recorded, as the check
//!   counted it, and a record that cannot be written changes no answer.
//! - **A server that failed is left alone for a minute**, and the person is warned at most once a
//!   minute meanwhile.
//! - **A checkout that governs no repository of the project** (its `repo` missing, unknown, or not
//!   the one its remote is) lets every edit through and says so at most once a minute, not on
//!   every edit.
//! - **Nothing is produced that the host cannot carry**, and nothing is fetched only to feed such
//!   an answer.
//! - **A worktree is wanted and given back outside every other rule.** A host that serves
//!   worktrees has its own way of making and removing one replaced by the guard's answer, so the
//!   guard answers it whether or not it is switched off and wherever the host asks, and makes the
//!   host's own worktree whenever the pool cannot serve one. Its take is the one call a hook waits
//!   minutes for, bounded by the host's timeout, and the one refusal not made by the server's
//!   verdict on an edit: every worktree of the pool held for as long as that deadline leaves before
//!   a reset.
//! - **Nobody works in a pool worktree they do not hold.** A session or agent working in one it
//!   holds no hold on takes it again when it is free, and is refused edits and commands when
//!   another holder has it, another agent of its own session included; this is read from this
//!   machine's records, so the common case asks the server nothing. Only a tool call let through is
//!   a sign of life in a worktree.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use time::OffsetDateTime;

use yw_domain::area::QualifiedArea;
use yw_domain::paths::{RelPath, RepoPath};
use yw_domain::push::{GitFacts, PushProtection, git_pushes};
use yw_domain::repo::RepoId;
use yw_domain::report::{ReportDay, Tally};
use yw_domain::settings::{EditPolicy, ProjectSettings};
use yw_domain::slot::{
    CommandVerdict, SimpleCommand, SlotCatalog, SlotHold, SlotName, command_verdict, slot_needed,
    slots_in_question, split_commands,
};

use crate::adapter::{HostAdapter, HostReply};
use crate::capabilities::Capabilities;
use crate::delivery;
use crate::event::{AgentKey, EventKind, HostEvent, SessionKey, Thread, ToolCall};
use crate::outcome::GuardOutcome;
use crate::ports::{
    Activity, Cached, Clock, CoordinationGateway, KnownSettings, PathAnswer, PortError, Seen,
    SessionRef, SlotState, Workspace, Workspaces,
};
use crate::registry::HostRegistry;
use crate::slots::KnownBoard;
use crate::text::Text;
use crate::upkeep::{
    DEFAULT_HEARTBEAT, Due, Freshness, INBOX_FRESH, STATUS_FRESH, WARN_EVERY, circuit_open,
    is_fresh,
};
use crate::wording;

/// One run of `yw hook <host> <event>`.
#[derive(Debug, Clone, Copy)]
pub struct HookRequest<'a> {
    /// The host's id as given.
    pub host: &'a str,
    /// The event's name as given.
    pub event: &'a str,
    /// The host's input.
    pub input: &'a [u8],
    /// Whether the guard is switched off on this machine.
    pub switched_off: bool,
    /// Whether the session opted into pushes while it waits for its person.
    pub pushes: bool,
    /// Whether the host's integration started the program by its older name.
    pub by_older_name: bool,
}

/// What a hook run answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookAnswer {
    /// The host's reply.
    pub reply: HostReply,
    /// A line for standard error, when no adapter could carry it.
    pub diagnostic: Option<Text>,
    /// The kind of the event, when the input could be read.
    pub kind: Option<EventKind>,
    /// The session the event is of, when the input could be read.
    pub session: Option<SessionKey>,
}

/// Why the guard could not decide.
enum Problem {
    /// The server could not be reached, now or within the last minute.
    Unreachable(String),
    /// The checkout governs no repository of the project's settings.
    Repository(String),
    /// Anything else, with its sentence.
    Refused(String),
}

impl From<PortError> for Problem {
    fn from(error: PortError) -> Self {
        match error {
            PortError::Unavailable(sentence) => Self::Unreachable(sentence),
            PortError::Refused(sentence) => Self::Refused(sentence),
        }
    }
}

/// The guard.
pub struct Guard<'a> {
    workspaces: &'a dyn Workspaces,
    clock: &'a dyn Clock,
}

impl<'a> Guard<'a> {
    /// A guard over these ports.
    pub fn new(workspaces: &'a dyn Workspaces, clock: &'a dyn Clock) -> Self {
        Self { workspaces, clock }
    }

    /// Answers one hook run. Never fails: every problem is an answer of no objection.
    pub fn answer(&self, registry: &HostRegistry, request: &HookRequest<'_>) -> HookAnswer {
        let Some(adapter) = registry.get(request.host) else {
            let diagnostic = (!request.switched_off)
                .then(|| Text::new(wording::unknown_host(request.host, &registry.ids())));
            return HookAnswer {
                reply: HostReply::empty(),
                diagnostic,
                kind: None,
                session: None,
            };
        };
        let event = adapter.parse(request.event, request.input);
        let kind = event.as_ref().ok().map(HostEvent::kind);
        let session = event.as_ref().ok().map(|event| event.session_key().clone());
        let outcome = match event {
            Ok(event) if request.switched_off => self
                .worktree_event(adapter, &event, true)
                .unwrap_or_else(|| {
                    self.count_switched_off(adapter, &event);
                    GuardOutcome::silent()
                }),
            _ if request.switched_off => GuardOutcome::silent(),
            Ok(event) => {
                let first = request
                    .by_older_name
                    .then(|| adapter.started_by_older_name());
                self.decide(adapter, &event, request.pushes, first)
            }
            Err(error) => GuardOutcome::notice(wording::unreadable(&error.to_string())),
        };
        HookAnswer {
            reply: adapter.render(request.event, &outcome),
            diagnostic: None,
            kind,
            session,
        }
    }

    /// Counts, on this machine and without the server, that the event's session runs with the
    /// guard switched off, in the checkout the event happens in.
    fn count_switched_off(&self, adapter: &dyn HostAdapter, event: &HostEvent) {
        if let Ok(Some(workspace)) = self.workspaces.open(event.cwd()) {
            let session = SessionRef {
                host: adapter.id(),
                key: event.session_key().clone(),
            };
            workspace
                .tallies()
                .switched_off(ReportDay::of(self.clock.now()), &session);
        }
    }

    /// The outcome of one event of the host `adapter` speaks for, in a session that opted into
    /// pushes or not, the brief starting with `brief_first` when one is given.
    pub fn decide(
        &self,
        adapter: &dyn HostAdapter,
        event: &HostEvent,
        pushes: bool,
        brief_first: Option<&'static str>,
    ) -> GuardOutcome {
        if let Some(outcome) = self.worktree_event(adapter, event, false) {
            return outcome;
        }
        let session = SessionRef {
            host: adapter.id(),
            key: event.session_key().clone(),
        };
        let workspace = match self.workspaces.open(event.cwd()) {
            Ok(Some(workspace)) => workspace,
            Ok(None) => return GuardOutcome::silent(),
            Err(error) => return GuardOutcome::notice(wording::failed(&error.to_string())),
        };
        let capabilities = adapter.capabilities();
        let push_notice = adapter
            .push_extension()
            .filter(|_| pushes && capabilities.push_to_idle)
            .map(|extension| extension.opt_in_notice());
        let run = Run {
            workspace: workspace.as_ref(),
            capabilities,
            session,
            now: self.clock.now(),
            push_notice,
            brief_first,
        };
        run.event(event)
    }
}

/// One event in one governed checkout.
struct Run<'w> {
    workspace: &'w dyn Workspace,
    capabilities: Capabilities,
    session: SessionRef,
    now: OffsetDateTime,
    /// What the brief says of pushes, when the session opted into them.
    push_notice: Option<&'static str>,
    /// The line the brief starts with, when there is one.
    brief_first: Option<&'static str>,
}

impl Run<'_> {
    fn event(&self, event: &HostEvent) -> GuardOutcome {
        self.stamp(event);
        let decided = match event {
            HostEvent::SessionStarted { cwd, .. } => self.session_started(cwd).map(Judged::plain),
            HostEvent::BeforeTool {
                cwd, call, agent, ..
            } => self.before_tool(cwd, call, agent.as_ref()),
            HostEvent::AfterTool {
                cwd, thread, agent, ..
            } => {
                self.leave_holders_beat(cwd, agent.as_ref());
                Ok(Judged::plain(self.deliver(
                    *thread,
                    self.capabilities.context_after_tool,
                    false,
                )))
            }
            HostEvent::PromptSubmitted { thread, .. } => Ok(Judged::plain(self.deliver(
                *thread,
                self.capabilities.context_at_prompt,
                true,
            ))),
            HostEvent::Stopped { .. }
            | HostEvent::WorktreeWanted { .. }
            | HostEvent::WorktreeReturned { .. } => return GuardOutcome::silent(),
            HostEvent::AgentEnded { agent, .. } => return self.agent_ended(agent),
            HostEvent::SessionEnded { .. } => {
                self.workspace.cache().forget_heartbeat(&self.session);
                return self.session_ended();
            }
        };
        let outcome = match decided {
            Ok(judged) => self.counted(judged),
            Err(problem) => self.no_decision(problem),
        };
        if matches!(event, HostEvent::BeforeTool { .. }) {
            return outcome;
        }
        let starting = matches!(event, HostEvent::SessionStarted { .. });
        self.keep_up(outcome, starting)
    }

    /// Stamps, on a host that can wake a session, whether the session works or waits: a push goes
    /// only to a session that waits. The stamp waits for no lock and no disk.
    fn stamp(&self, event: &HostEvent) {
        if !self.capabilities.push_to_idle {
            return;
        }
        let activity = match event {
            HostEvent::SessionStarted { .. } | HostEvent::Stopped { .. } => Activity::Waiting,
            HostEvent::AfterTool { .. } | HostEvent::PromptSubmitted { .. } => Activity::Working,
            HostEvent::BeforeTool { .. }
            | HostEvent::WorktreeWanted { .. }
            | HostEvent::WorktreeReturned { .. }
            | HostEvent::AgentEnded { .. }
            | HostEvent::SessionEnded { .. } => return,
        };
        self.workspace
            .ledger()
            .stamp(&self.session, activity, self.now);
    }

    fn session_started(&self, cwd: &Path) -> Result<GuardOutcome, Problem> {
        let elsewhere = self.not_the_holder(cwd, None);
        if !self.capabilities.context_at_start {
            return Ok(GuardOutcome::silent());
        }
        let known = self.settings()?;
        let cache = self.workspace.cache();
        let mut status = cache.status();
        let mut inbox = cache.inbox();
        let stale =
            |at: Option<OffsetDateTime>, limit| at.is_none_or(|at| !is_fresh(at, self.now, limit));
        let mut notice = None;
        if stale(status.as_ref().map(|s| s.at), STATUS_FRESH)
            || stale(inbox.as_ref().map(|i| i.at), INBOX_FRESH)
        {
            match self.call(|gateway| Ok((gateway.status()?, gateway.inbox()?))) {
                Ok((fresh_status, fresh_inbox)) => {
                    status = Some(Cached {
                        value: fresh_status,
                        at: self.now,
                    });
                    inbox = Some(Cached {
                        value: fresh_inbox,
                        at: self.now,
                    });
                }
                Err(problem) => {
                    notice = self.problem_notice(problem);
                }
            }
        }
        let status_age = status
            .as_ref()
            .filter(|cached| !is_fresh(cached.at, self.now, STATUS_FRESH))
            .map(|cached| self.now - cached.at);
        let brief = wording::Brief {
            member: &known.value.member,
            policy: known.value.settings.edit_policy(),
            status: status.as_ref().map(|cached| &cached.value),
            inbox: inbox.as_ref().map(|cached| &cached.value),
            status_age,
            newer: cache.newer_release(),
            now: self.now,
        };
        let mut text = self
            .brief_first
            .map_or_else(String::new, |first| format!("{first}\n"));
        text.push_str(&brief.text());
        if let Some(refusal) = elsewhere {
            text.push('\n');
            text.push_str(&wording::started_where_not_the_holder(&refusal));
        }
        if let Some(push) = self.push_notice {
            text.push('\n');
            text.push_str(push);
        }
        let notice = match (notice, self.workspace.config_advice()) {
            (notice, None) => notice,
            (None, Some(advice)) => Some(Text::new(advice)),
            (Some(notice), Some(advice)) => {
                Some(Text::new(format!("{}\n{advice}", notice.as_str())))
            }
        };
        Ok(GuardOutcome::NoObjection {
            context: Some(Text::new(text)),
            notice,
        })
    }

    fn before_tool(
        &self,
        cwd: &Path,
        call: &ToolCall,
        agent: Option<&AgentKey>,
    ) -> Result<Judged, Problem> {
        let deniable = match call {
            ToolCall::Edit { .. } => self.capabilities.deny_edit,
            ToolCall::Shell { .. } => self.capabilities.deny_shell,
            ToolCall::Other => false,
        };
        let holding = if deniable {
            self.holding(cwd, agent)
        } else {
            worktrees::Holding::Go
        };
        if let worktrees::Holding::Refused(refusal) = holding {
            return Ok(Judged::plain(GuardOutcome::Deny {
                reason: Text::new(refusal),
            }));
        }
        let managed = self.workspace.managed_run();
        if managed && matches!(holding, worktrees::Holding::Free(_)) {
            return Ok(Judged::plain(GuardOutcome::Deny {
                reason: Text::new(worktrees::RUN_HOLD_LOST),
            }));
        }
        let paths = worktrees::tool_paths(call);
        if paths
            .iter()
            .any(|path| !self.workspace.run_path_allowed(cwd, path))
        {
            return Ok(Judged::plain(GuardOutcome::Deny {
                reason: Text::new("This tool addresses a path outside the active run's worktree."),
            }));
        }
        let judged = match call {
            ToolCall::Edit { paths } if self.capabilities.deny_edit => self.edits(cwd, paths),
            ToolCall::Shell { command } if self.capabilities.deny_shell => {
                self.shell(cwd, command).map_err(Undecided::from)
            }
            ToolCall::Edit { .. } | ToolCall::Shell { .. } | ToolCall::Other => {
                Ok(Judged::plain(GuardOutcome::silent()))
            }
        };
        if managed && judged.is_err() {
            return Ok(Judged::plain(GuardOutcome::Deny {
                reason: Text::new("The active run could not confirm permission for this tool."),
            }));
        }
        let denied = matches!(
            judged,
            Ok(Judged {
                outcome: GuardOutcome::Deny { .. },
                ..
            })
        );
        if denied {
            return judged.map_err(|undecided| undecided.problem);
        }
        if let worktrees::Holding::Free(name) = &holding
            && let Some(refusal) = self.retake(name, agent)
        {
            return Ok(Judged::plain(GuardOutcome::Deny {
                reason: Text::new(refusal),
            }));
        }
        self.leave_beats(cwd, &paths, agent);
        let unchecked = match &judged {
            Ok(judged) => judged.unchecked.as_ref(),
            Err(undecided) => undecided.unchecked.as_ref(),
        };
        if let Some(unchecked) = unchecked.filter(|_| !managed) {
            unchecked.record(self.workspace);
        }
        judged.map_err(|undecided| undecided.problem)
    }

    /// The outcome of a judgement, a refusal counted on this machine and ending with the id it is
    /// counted under.
    fn counted(&self, judged: Judged) -> GuardOutcome {
        let Judged {
            outcome,
            mut refused,
            ..
        } = judged;
        refused.sort_unstable();
        refused.dedup();
        let GuardOutcome::Deny { reason } = outcome else {
            return outcome;
        };
        if refused.is_empty() {
            return GuardOutcome::Deny { reason };
        }
        match self
            .workspace
            .tallies()
            .refused(ReportDay::of(self.now), &refused)
        {
            Some(id) => GuardOutcome::Deny {
                reason: Text::new(format!("{reason}\n{}", wording::refusal_named(&id))),
            },
            None => GuardOutcome::Deny { reason },
        }
    }

    /// The edit check. The paths answered from what this machine knows, and those no area
    /// governs, are let through without the server; the others are asked about. When the server
    /// gives no decision on them, they are let through as well, and recorded with the rest.
    fn edits(&self, cwd: &Path, paths: &[PathBuf]) -> Result<Judged, Undecided> {
        let mut inside: Vec<RelPath> = Vec::new();
        for path in paths {
            if let Some(relative) = self.workspace.relative(cwd, path)
                && !inside.contains(&relative)
            {
                inside.push(relative);
            }
        }
        if inside.is_empty() {
            return Ok(Judged::plain(GuardOutcome::silent()));
        }
        let known = self.settings()?;
        let settings = &known.value.settings;
        let repo = self
            .workspace
            .repo(settings)
            .map_err(|error| Problem::Repository(error.to_string()))?;
        let (governed, ungoverned): (Vec<RelPath>, Vec<RelPath>) =
            inside.into_iter().partition(|path| {
                settings.is_governed(&RepoPath {
                    repo: repo.clone(),
                    path: path.clone(),
                })
            });
        let held = self.held_by_me(&known.value);
        let (answered, ask): (Vec<RelPath>, Vec<RelPath>) = governed
            .into_iter()
            .partition(|path| answered_by_hold(settings, &repo, path, &held));
        let unchecked = Unchecked {
            areas: answered
                .iter()
                .filter_map(|path| area_of(settings, &repo, path))
                .collect(),
            outside: !ungoverned.is_empty(),
        };
        if ask.is_empty() {
            return Ok(Judged::plain(GuardOutcome::silent()).letting(unchecked));
        }
        let branch = self.workspace.branch();
        let checked = self
            .call(|gateway| gateway.edit_check(&self.session, &repo, branch.as_ref(), &ask))
            .and_then(|answers| {
                if answers.len() == ask.len() {
                    Ok(answers)
                } else {
                    Err(Problem::Unreachable(
                        "the server answered for a different number of files than it was asked \
                         about."
                            .to_owned(),
                    ))
                }
            });
        let answers = match checked {
            Ok(answers) => answers,
            Err(problem) => {
                return Err(Undecided {
                    problem,
                    unchecked: Some(unchecked.and_unanswered(settings, &repo, &ask)),
                });
            }
        };
        let wide = self.wide_named_by_me(&known.value);
        Ok(self
            .verdicts(settings, &repo, &ask, &answers, &wide)
            .letting(unchecked))
    }

    /// The command check: the line is split and judged on this machine, against the cached
    /// settings and the fresh state of the few slots its verdict reads. The line itself never
    /// leaves the machine. A line that needs no slot by its pattern, and is in question only for
    /// the refs it pushes to, is judged against the slots of the cached status while it is fresh,
    /// as freezes are best effort; `yw check --push` asks the server. A push is judged against the protected branches from the settings and
    /// the checkout's git settings alone, failing closed; git is asked only about a line that
    /// pushes, in a project that protects a branch, and a line that touches no slot is answered
    /// without the server. A line that neither pushes nor touches a slot needs nothing from the
    /// checkout, so it never draws a warning about it.
    fn shell(&self, cwd: &Path, command: &str) -> Result<Judged, Problem> {
        let known = self.settings()?;
        let settings = &known.value.settings;
        let catalog = settings.slots();
        let commands = split_commands(command);
        let governed: Vec<&SimpleCommand> = commands.iter().collect();
        let pushes = git_pushes(&governed);
        let here = |dir: &str| self.workspace.contains_dir(cwd, dir);
        let protects = settings
            .repos()
            .iter()
            .any(|repo| !repo.protected_refs.is_empty());
        let judged = protects && !pushes.is_empty();
        let facts: Option<GitFacts> = if judged {
            self.workspace.git_facts(cwd)
        } else {
            None
        };
        let protection = PushProtection {
            pusher: &known.value.member,
            settings,
            facts: facts.as_ref(),
            here: &here,
        };
        if judged && let Some(refusal) = protection.refusal(&pushes) {
            return Ok(command_judged(
                &refusal,
                &KnownBoard::of(&[], &known.value.member),
            ));
        }
        if catalog.slots().is_empty() {
            return Ok(Judged::plain(GuardOutcome::silent()));
        }
        let repo = self
            .workspace
            .repo(settings)
            .map_err(|error| Problem::Repository(error.to_string()))?;
        let names = slots_in_question(&commands, &repo, catalog);
        if names.is_empty() {
            return Ok(Judged::plain(GuardOutcome::silent()));
        }
        let states = match self.cached_freezes(&commands, catalog, &names) {
            Some(states) => states,
            None => self.call(|gateway| gateway.slots(&names))?,
        };
        let known_board = KnownBoard::of(&states, &known.value.member);
        let verdict = command_verdict(
            &commands,
            &repo,
            catalog,
            &known_board.board,
            known_board.me,
            judged.then_some(&protection),
        );
        Ok(command_judged(&verdict, &known_board))
    }

    /// The state of `names` from the cached status, when it is fresh and the line is in question
    /// only for the refs it pushes to; `None` when the server is to be asked.
    fn cached_freezes(
        &self,
        commands: &[SimpleCommand],
        catalog: &SlotCatalog,
        names: &[SlotName],
    ) -> Option<Vec<SlotState>> {
        if slot_needed(commands, catalog).is_some() {
            return None;
        }
        let cached = self
            .workspace
            .cache()
            .slot_states()
            .filter(|cached| is_fresh(cached.at, self.now, STATUS_FRESH))?;
        names
            .iter()
            .map(|name| {
                cached
                    .value
                    .iter()
                    .find(|state| state.slot == *name)
                    .cloned()
            })
            .collect()
    }

    /// What a session may be shown between its tool calls or with a prompt: only on the main
    /// thread of a host that carries it there, only what the background sync won for this session
    /// and was not pushed to it, or what was pushed to it while it waited and is due because
    /// nothing showed it was seen, read from this
    /// machine without waiting for anything, once a minute at most and never twice. A prompt shows
    /// the person is there, so what was pushed to the session no longer waits to be shown.
    fn deliver(&self, thread: Thread, carried: bool, prompt: bool) -> GuardOutcome {
        if !carried || thread != Thread::Main {
            return GuardOutcome::silent();
        }
        let cache = self.workspace.cache();
        let Some(member) = cache
            .settings()
            .ok()
            .flatten()
            .map(|known| known.value.member)
        else {
            return GuardOutcome::silent();
        };
        let won = cache
            .inbox()
            .map(|inbox| delivery::won_by(&inbox.value, &self.session))
            .unwrap_or_default();
        let Some(entry) = self.workspace.ledger().open(&self.session) else {
            return GuardOutcome::silent();
        };
        let read = entry.read();
        let ledger = if prompt {
            delivery::after_seen(&read, &Seen::Person)
        } else {
            read.clone()
        };
        let mut candidates = delivery::due_pushes(&ledger, self.now);
        for pending in won {
            let subject = pending.subject();
            let pushed = ledger
                .pushed
                .iter()
                .any(|pushed| pushed.pending.subject() == subject);
            if !pushed && !candidates.iter().any(|known| known.subject() == subject) {
                candidates.push(pending);
            }
        }
        let Some((show, after)) = delivery::choose(&ledger, &candidates, &member, self.now) else {
            if ledger != read {
                entry.write(&ledger);
            }
            return GuardOutcome::silent();
        };
        if !entry.write(&after) {
            return GuardOutcome::silent();
        }
        GuardOutcome::context(wording::delivered(&show))
    }

    /// Answers the server gave for `paths`. An area an allowed edit lies in is remembered as held
    /// by the member, so the next edit there needs no call — unless one of the member's wide claims
    /// names it: a wide claim holds nothing it names, so whoever claims that area next must be
    /// asked about again.
    fn verdicts(
        &self,
        settings: &ProjectSettings,
        repo: &RepoId,
        paths: &[RelPath],
        answers: &[PathAnswer],
        wide: &BTreeSet<QualifiedArea>,
    ) -> Judged {
        let mut refusals = Vec::new();
        let mut refused = Vec::new();
        let mut notes = Vec::new();
        let mut now_held = Vec::new();
        for (path, answer) in paths.iter().zip(answers) {
            let area = area_of(settings, repo, path);
            match answer {
                PathAnswer::Allowed => {
                    now_held.extend(area.filter(|area| !wide.contains(area)));
                }
                PathAnswer::Granted { .. } => {}
                PathAnswer::Noted {
                    rule,
                    note,
                    recipe,
                    touched_by,
                } => notes.push(wording::noted(
                    path,
                    rule,
                    note.as_ref(),
                    recipe.as_ref(),
                    touched_by,
                )),
                PathAnswer::NeedsClaim => {
                    refusals.push(wording::needs_claim(path, area.as_ref()));
                    refused.push(Tally::NeedsClaim);
                }
                PathAnswer::HeldBy {
                    holder,
                    item,
                    item_ref,
                    area,
                    way,
                } => {
                    refusals.push(wording::held_by(
                        path,
                        holder.as_ref(),
                        &wording::item_name(*item, item_ref.as_ref()),
                        area,
                        way,
                    ));
                    refused.push(Tally::HeldBy);
                }
            }
        }
        if !self.workspace.managed_run()
            && settings.edit_policy() == EditPolicy::RequireClaim
            && !now_held.is_empty()
        {
            self.workspace.cache().note_holds(&now_held, self.now);
        }
        if !refusals.is_empty() {
            return Judged {
                outcome: GuardOutcome::Deny {
                    reason: Text::new(refusals.join("\n")),
                },
                refused,
                unchecked: None,
            };
        }
        if notes.is_empty() {
            Judged::plain(GuardOutcome::silent())
        } else {
            Judged::plain(GuardOutcome::context(notes.join("\n")))
        }
    }

    /// The areas the member is known to hold, from a fresh status or a recent edit check.
    fn held_by_me(&self, known: &KnownSettings) -> BTreeSet<QualifiedArea> {
        if self.workspace.managed_run() {
            return BTreeSet::new();
        }
        let cache = self.workspace.cache();
        let mut held: BTreeSet<QualifiedArea> = cache
            .noted_holds()
            .into_iter()
            .filter(|noted| is_fresh(noted.at, self.now, STATUS_FRESH))
            .map(|noted| noted.value)
            .collect();
        if let Some(status) = cache.status()
            && is_fresh(status.at, self.now, STATUS_FRESH)
        {
            held.extend(
                status
                    .value
                    .holds
                    .into_iter()
                    .filter(|hold| !hold.managed_run && hold.holder == known.member)
                    .map(|hold| hold.area),
            );
        }
        held
    }

    /// The areas the member's live wide claims name, as the last status this machine read says.
    fn wide_named_by_me(&self, known: &KnownSettings) -> BTreeSet<QualifiedArea> {
        self.workspace
            .cache()
            .status()
            .map(|status| {
                status
                    .value
                    .wide
                    .into_iter()
                    .filter(|line| line.holder == known.member)
                    .flat_map(|line| line.areas.into_iter().map(|area| area.area))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The settings as cached, or fetched when this machine has none yet.
    fn settings(&self) -> Result<Cached<KnownSettings>, Problem> {
        if let Some(cached) = self.workspace.cache().settings()? {
            return Ok(cached);
        }
        let value = self.call(|gateway| gateway.settings())?;
        Ok(Cached {
            value,
            at: self.now,
        })
    }

    /// A call to the server, unless it failed within the last minute. A failure opens the
    /// circuit; a success closes it.
    fn call<T>(
        &self,
        call: impl FnOnce(&dyn CoordinationGateway) -> Result<T, PortError>,
    ) -> Result<T, Problem> {
        if circuit_open(self.workspace.cache().unreachable_since(), self.now) {
            return Err(Problem::Unreachable(
                "the server could not be reached a moment ago.".to_owned(),
            ));
        }
        self.call_through(call)
    }

    /// A call to the server even when it failed within the last minute, for an act that happens
    /// once and is lost unless it reaches the server. A failure opens the circuit; a success
    /// closes it.
    fn call_through<T>(
        &self,
        call: impl FnOnce(&dyn CoordinationGateway) -> Result<T, PortError>,
    ) -> Result<T, Problem> {
        let cache = self.workspace.cache();
        let since = cache.unreachable_since();
        match call(self.workspace.gateway()) {
            Ok(value) => {
                if since.is_some() {
                    cache.clear_unreachable();
                }
                Ok(value)
            }
            Err(PortError::Unavailable(sentence)) => {
                cache.mark_unreachable(self.now);
                Err(Problem::Unreachable(sentence))
            }
            Err(error) => Err(error.into()),
        }
    }

    fn no_decision(&self, problem: Problem) -> GuardOutcome {
        GuardOutcome::NoObjection {
            context: None,
            notice: self.problem_notice(problem),
        }
    }

    /// The notice for a problem; for an unreachable server and for a checkout that governs no
    /// repository, only once a minute.
    fn problem_notice(&self, problem: Problem) -> Option<Text> {
        match problem {
            Problem::Repository(sentence) => {
                let cache = self.workspace.cache();
                if cache
                    .last_repo_warning()
                    .is_some_and(|at| is_fresh(at, self.now, WARN_EVERY))
                {
                    return None;
                }
                cache.mark_repo_warning(self.now);
                Some(Text::new(wording::failed(&sentence)))
            }
            Problem::Unreachable(sentence) => {
                self.workspace
                    .tallies()
                    .unreachable(ReportDay::of(self.now));
                let cache = self.workspace.cache();
                if cache
                    .last_warning()
                    .is_some_and(|at| is_fresh(at, self.now, WARN_EVERY))
                {
                    return None;
                }
                cache.mark_warning(self.now);
                Some(Text::new(wording::unreachable(&sentence)))
            }
            Problem::Refused(sentence) => Some(Text::new(wording::failed(&sentence))),
        }
    }

    /// Starts the background upkeep when something is due; a failure to start it joins the outcome
    /// as a notice. Only the start of a session may ask for the daily check for a newer client,
    /// and while the server is known to be unreachable that check is all that is started: a client
    /// the server no longer serves still learns what to update to.
    fn keep_up(&self, outcome: GuardOutcome, starting: bool) -> GuardOutcome {
        let cache = self.workspace.cache();
        let settings = cache.settings().ok().flatten();
        let freshness = Freshness {
            heartbeat_every: settings.as_ref().map_or(DEFAULT_HEARTBEAT, |cached| {
                cached.value.settings.heartbeat_every()
            }),
            last_heartbeat: cache.last_heartbeat(&self.session),
            settings_at: settings.as_ref().map(|cached| cached.at),
            status_at: cache.status().map(|cached| cached.at),
            inbox_at: cache.inbox().map(|cached| cached.at),
            versions_at: cache.versions_checked_at(),
            newest_worktree_beat: cache.newest_worktree_beat(),
            worktree_beats_sent_at: cache.worktree_beats_sent_at(),
        };
        let mut due = Due::at(self.now, &freshness);
        due.update &= starting;
        if circuit_open(cache.unreachable_since(), self.now) {
            due = due.update_only();
        }
        if !due.any() {
            return outcome;
        }
        match self.workspace.upkeep().start(&self.session, self.now, due) {
            Ok(_) => outcome,
            Err(error) => with_notice(outcome, wording::upkeep_failed(&error.to_string())),
        }
    }
}

/// A hold as a refusal names it.
fn shown<'a>(hold: &'a SlotHold, known: &'a KnownBoard) -> wording::HoldShown<'a> {
    wording::HoldShown {
        slot: &hold.slot,
        holder: known.handle(hold.member),
        purpose: &hold.purpose,
        until: hold.expires_at,
    }
}

/// Why the guard could not decide on a tool call, and the edits it lets through all the same,
/// recorded once the tool call is let through.
struct Undecided {
    problem: Problem,
    unchecked: Option<Unchecked>,
}

impl From<Problem> for Undecided {
    /// A problem met before any edit was known to be let through.
    fn from(problem: Problem) -> Self {
        Self {
            problem,
            unchecked: None,
        }
    }
}

/// An outcome, the kinds of refusal it carries, each counted once, and the edits it lets through
/// without asking the server, recorded once the tool call is let through.
struct Judged {
    outcome: GuardOutcome,
    refused: Vec<Tally>,
    unchecked: Option<Unchecked>,
}

impl Judged {
    /// An outcome that refuses nothing and lets no edit through unasked.
    fn plain(outcome: GuardOutcome) -> Self {
        Self {
            outcome,
            refused: Vec::new(),
            unchecked: None,
        }
    }

    /// The same, letting these edits through unasked.
    fn letting(self, unchecked: Unchecked) -> Self {
        Self {
            unchecked: Some(unchecked),
            ..self
        }
    }
}

/// The kind a command's verdict is counted as, when it refuses.
const fn command_tally(verdict: &CommandVerdict) -> Option<Tally> {
    match verdict {
        CommandVerdict::Free | CommandVerdict::Holding { .. } => None,
        CommandVerdict::NeedsSlot { .. } => Some(Tally::NeedsSlot),
        CommandVerdict::NeedsPermission { .. } => Some(Tally::NeedsPermission),
        CommandVerdict::Frozen { .. } => Some(Tally::Frozen),
    }
}

/// The outcome of a command's verdict, with the kind it is counted as.
fn command_judged(verdict: &CommandVerdict, known: &KnownBoard) -> Judged {
    Judged {
        outcome: command_outcome(verdict, known),
        refused: command_tally(verdict).into_iter().collect(),
        unchecked: None,
    }
}

/// The outcome of a command's verdict: a refusal naming the slot, its holder, the queue and the
/// ways on, or no objection.
fn command_outcome(verdict: &CommandVerdict, known: &KnownBoard) -> GuardOutcome {
    match verdict {
        CommandVerdict::Free | CommandVerdict::Holding { .. } => GuardOutcome::silent(),
        CommandVerdict::NeedsSlot {
            slot,
            holder,
            waiting,
            offered_to_me,
            run_only,
        } => {
            let theirs = holder.as_ref().filter(|hold| hold.member != known.me);
            let offered_until = if *offered_to_me {
                known
                    .board
                    .offers
                    .iter()
                    .find(|offer| offer.member == known.me)
                    .map(|offer| offer.until)
            } else {
                None
            };
            let reason = wording::needs_slot(&wording::SlotNeeded {
                slot,
                hold: theirs.map(|hold| shown(hold, known)),
                waiting: *waiting,
                offered_until,
                run_only: *run_only,
                held_by_me: holder.as_ref().is_some_and(|hold| hold.member == known.me),
            });
            GuardOutcome::Deny {
                reason: Text::new(reason),
            }
        }
        CommandVerdict::NeedsPermission {
            target,
            pushers,
            certain,
            pushed,
        } => GuardOutcome::Deny {
            reason: Text::new(wording::needs_permission(
                target,
                pushers,
                *certain,
                pushed.as_deref(),
            )),
        },
        CommandVerdict::Frozen {
            slot,
            holder,
            purpose,
            until,
            target,
            frozen,
        } => {
            let hold = wording::HoldShown {
                slot,
                holder: known.handle(*holder),
                purpose,
                until: *until,
            };
            GuardOutcome::Deny {
                reason: Text::new(wording::frozen(slot, &hold, target, frozen)),
            }
        }
    }
}

/// The outcome with `notice` added, unless it already carries one or denies.
fn with_notice(outcome: GuardOutcome, notice: String) -> GuardOutcome {
    match outcome {
        GuardOutcome::NoObjection {
            context,
            notice: None,
        } => GuardOutcome::NoObjection {
            context,
            notice: Some(Text::new(notice)),
        },
        other @ (GuardOutcome::NoObjection { .. }
        | GuardOutcome::Deny { .. }
        | GuardOutcome::Worktree { .. }
        | GuardOutcome::NoWorktree { .. }) => other,
    }
}

/// The edits of one tool call the guard let through without a decision of the server: the areas
/// of paths answered from what this machine knew the member holds or that the server gave no
/// decision on, and whether a path no area contains was among them.
struct Unchecked {
    areas: BTreeSet<QualifiedArea>,
    outside: bool,
}

impl Unchecked {
    /// The same, with `paths` the server gave no decision on: the area of each, or outside every
    /// area for one no area contains.
    fn and_unanswered(
        mut self,
        settings: &ProjectSettings,
        repo: &RepoId,
        paths: &[RelPath],
    ) -> Self {
        for path in paths {
            match area_of(settings, repo, path) {
                Some(area) => {
                    self.areas.insert(area);
                }
                None => self.outside = true,
            }
        }
        self
    }

    /// Records them for the next heartbeat, when there is anything to record.
    fn record(&self, workspace: &dyn Workspace) {
        if self.areas.is_empty() && !self.outside {
            return;
        }
        let areas: Vec<QualifiedArea> = self.areas.iter().cloned().collect();
        workspace.unchecked_edits().record(&areas, self.outside);
    }
}

/// The area containing a path of the repository, when one does.
fn area_of(settings: &ProjectSettings, repo: &RepoId, path: &RelPath) -> Option<QualifiedArea> {
    let spec = settings.repo(repo)?;
    spec.area_for(path).map(|area| spec.qualify(&area.name))
}

/// Whether the member's own hold answers for a path: it lies in an area they hold and no
/// hot-file rule has a say on it.
fn answered_by_hold(
    settings: &ProjectSettings,
    repo: &RepoId,
    path: &RelPath,
    held: &BTreeSet<QualifiedArea>,
) -> bool {
    let Some(spec) = settings.repo(repo) else {
        return false;
    };
    spec.hot_rule_for(path).is_none()
        && area_of(settings, repo, path).is_some_and(|area| held.contains(&area))
}

mod worktrees;

#[cfg(test)]
mod tests;
