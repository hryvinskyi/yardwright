//! What is written down of a run: the run itself, and what its work needs from the item, the
//! checkout, the server and the forge.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use yw_client::api::{ItemFile, OwnedClaim};
use yw_domain::commit::CommitSha;
use yw_domain::ids::{HoldId, ItemId, SessionId};
use yw_domain::item::ExternalRef;
use yw_domain::review::PrRef;
use yw_domain::run::RunState;
use yw_domain::run::agents::ProfileName;
use yw_domain::run::start_point::NewBranchName;
use yw_domain::run::story::PublishedStory;
use yw_run::{PublicationAttempt, PublicationTarget, State, StepAnswer, Workplace};
use yw_run_local::{Progress, RunSettings, StageEvent, StageMetric, StageResult};

use crate::commands::run::lease::Lease;

#[path = "beginning.rs"]
mod beginning;
pub use beginning::{AgreedCode, Beginning, ClaimStands, PullThen, RunThen, TakenOn};
#[path = "look.rs"]
mod look;
pub use look::Look;
#[path = "pending.rs"]
mod pending;
pub(in crate::commands::run) use pending::{PendingCode, PendingNotice, PublicationPending};
#[path = "went_apart.rs"]
mod went_apart;
pub use went_apart::{NewBase, SeenApart};

/// A run, and what its work needs from the item and the checkout.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    /// The item's title when the run started.
    pub title: String,
    /// What the item said then.
    pub text: String,
    /// The files it had then, but for those removed from it since.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<ItemFile>,
    /// The checkout the run works for.
    pub checkout: PathBuf,
    /// The areas its claim declares.
    pub areas: Vec<String>,
    /// Where it was asked to begin; none for a run from its base.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub beginning: Option<Beginning>,
    /// The code of a fork in its base that its person agreed to beside what the place it begins from tells of.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agreed_fork_code: Option<AgreedCode>,
    /// The name its person chose for its branch; none for the name yw gives.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<NewBranchName>,
    /// The profile its person chose; none where they chose none, and in a journal that does not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<ProfileName>,
    /// The run.
    pub progress: Progress,
    /// The tree successfully created before the run received its claim.
    #[serde(default)]
    pub preparing_tree: Option<Workplace>,
    /// When the run was last seen to have the branch of its name; none before that, and in a journal that does
    /// not say.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "time::serde::rfc3339::option"
    )]
    pub named_at: Option<OffsetDateTime>,
    /// The original registered pool slot, retained while waiting for an answer.
    #[serde(default)]
    pub lease: Option<Lease>,
    /// The effective local settings and resolved hosts saved before preparation.
    #[serde(default)]
    pub policy: Option<Policy>,
    /// Whether the `yw` that led the run last has it keep the agents, the base and the look of its
    /// pull request it began with, whatever the settings say since. One that does not know of this
    /// compares them with the settings, and leaves the mark out of the record when it writes it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub keeps_its_own: bool,
    /// Whether the `yw` that led the run last knows the keys `copy` and `clean_up` of the run settings.
    /// One that does not reads no file that has them, and leaves the mark out of the record when it
    /// writes it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub knows_copy_and_clean_up: bool,
    /// Whether the `yw` that led the run last knows the keys `environment` and `tool_servers` of the run
    /// settings, by the same rule.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub knows_environment_and_tool_servers: bool,
    /// Whether the server was told where the run's work stands: its pull request recorded on the
    /// claim, the claim released after all that goes before it, or the agent's questions put on the
    /// item.
    pub told: bool,
    /// The hold that keeps the item from others while the run waits for an answer.
    #[serde(default)]
    pub hold: Option<HoldId>,
    /// The number of the latest answer of the run that stands on the item, for a person to read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub noted_answer: Option<u32>,
    /// The hold that puts the item before its person once the run answered. It outlasts the run: only
    /// a person lifts it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answered_hold: Option<HoldId>,
    /// A remote answer saved before resuming the run or lifting its question hold.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_answer: Option<RemoteAnswer>,
    /// The related items' existing claims, in order of selection.
    #[serde(default)]
    pub related: Vec<LinkedClaim>,
    /// The original claim on the primary item, after claiming.
    #[serde(default)]
    pub primary: Option<LinkedClaim>,
    /// The claim of its member that the run asked for; none when it claimed the item itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taken_on: Option<TakenOn>,
    /// The run's session, recorded before requesting a claim.
    #[serde(default)]
    pub claim_session: Option<SessionId>,
    /// A claim request was started and its outcome has yet to be recorded.
    #[serde(default)]
    pub claim_in_flight: bool,
    /// Proof that this run took the claim rather than borrowing a member's existing one.
    #[serde(default)]
    pub primary_ownership: Option<OwnedClaim>,
    /// The normalized repository and base selected before the run began work.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub destination: Option<Destination>,
    /// The last durable mutation boundary and immutable checked target.
    #[serde(default)]
    pub publication: Option<PublicationAttempt>,
    /// The pull request as it was last published, while the agent works on what its checks refused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub standing: Option<PublicationAttempt>,
    /// The commit the pull request showed when work on it was taken up again, where that is the
    /// forge's merge of the published one and the base.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shown: Option<CommitSha>,
    /// The review that its person asked for, until the pull request is given back to them after it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub look: Option<Look>,
    /// What the run left on its branch when its work on the open pull request ended before it was
    /// published, until it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kept: Option<KeptWork>,
    /// The other base that the pull request gets once its work was accepted with it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_base: Option<NewBase>,
    /// What the pull request was last seen to show that the run did not do.
    #[serde(default, skip_serializing_if = "SeenApart::is_none")]
    pub apart: SeenApart,
    /// The earlier publications whose text the pull request can still have.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub text_of: Vec<PublicationTarget>,
    /// What the forge's checks said of the published commit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ci: Option<CiRecord>,
    /// Claims that have acknowledged the pull request.
    #[serde(default)]
    pub acknowledged: BTreeSet<ItemId>,
    /// Claims that have been settled after merge or closure.
    #[serde(default)]
    pub settled: BTreeSet<ItemId>,
    /// Whether the run is known to have opened the pull request it works in, whoever put commits there since.
    /// A record that does not say tells it by the phase of its publication.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub opened_pull: bool,
    /// Whether a confirmed creation's optional label was added.
    #[serde(default)]
    pub labeled: bool,
    /// A recoverable publication or handoff failure.
    #[serde(default)]
    pub pending: Option<PublicationPending>,
    /// A failed poll, tracked independently of unfinished publication work.
    #[serde(default)]
    pub status_read_failure: Option<PendingNotice>,
    /// Stage attempts, saved with their state transitions.
    #[serde(default)]
    pub stages: Vec<StageMetric>,
    /// Marks records whose failure descriptions exclude child process output.
    #[serde(default)]
    pub safe_diagnostics: bool,
    /// Whether a terminal run still has a standalone tree to save or remove.
    #[serde(default)]
    pub cleanup_pending: bool,
    /// How far the deletion of the branch that the run made came, once its work was deleted. A later run can
    /// have that name then. None says only that yw did not delete the branch: its person can have done it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch_deletion: Option<BranchDeletion>,
}

/// How far the deletion of a run's branch came.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BranchDeletion {
    /// The branch was about to go. Whether it went is not known.
    Begun {
        /// The commit it stood at.
        at: CommitSha,
    },
    /// The branch is gone.
    Done,
}

impl Record {
    /// The item the run is an attempt at.
    pub const fn item(&self) -> ItemId {
        self.progress.run.item()
    }

    /// The story of the work the run's pull request holds: that of the latest publication, or of the
    /// one before it while the latest has yet to reach the pull request. Work that was published
    /// without a story has none: what was told of earlier work says nothing of it.
    pub fn published_story(&self) -> Option<PublishedStory> {
        let (target, pull) = self.published()?;
        Some(PublishedStory {
            story: target.story.clone()?,
            pull: pull.clone(),
            shared: target.account.is_some(),
        })
    }

    /// The latest publication of the run that reached a pull request, and which one. Where the run goes on
    /// there from a commit of others since, that is the one below this commit.
    pub fn published(&self) -> Option<(&PublicationTarget, &PrRef)> {
        let attempts = || [&self.publication, &self.standing].into_iter().flatten();
        let latest =
            attempts().find_map(|attempt| Some((&attempt.target, attempt.published_in()?)));
        latest.or_else(|| {
            let pull = attempts().find_map(|attempt| attempt.shown_in())?;
            Some((self.text_of.last()?, pull))
        })
    }

    /// The commit of its pull request that others put theirs on top of: what the run published last, or where
    /// it began there.
    pub fn its_last_work(&self) -> Option<&CommitSha> {
        let published = self.published().map(|(target, _)| &target.head);
        published.or_else(|| Some(&self.begins_in()?.asked.head))
    }

    /// The pull request in which the run's branch waits for its person, and what that was last given or
    /// began with.
    pub fn in_a_pull(&self) -> Option<(&PublicationTarget, &PrRef)> {
        let attempt = self.publication.as_ref()?;
        Some((&attempt.target, attempt.shown_in()?))
    }

    /// The pull request that shows the branch of the run, whoever opened that one and whether the run is over
    /// or not; none until it is known.
    pub fn shown_in(&self) -> Option<&PrRef> {
        let mut attempts = [&self.publication, &self.standing].into_iter().flatten();
        let shown = attempts.find_map(PublicationAttempt::shown_in);
        shown.or_else(|| self.progress.run.published())
    }

    /// The pull request that the run is in or is to begin in; none once it is over.
    pub fn works_in(&self) -> Option<&PrRef> {
        let begins_in = || self.begins_in().map(|then| &then.asked.pr);
        let pull = self.progress.run.published().or_else(begins_in);
        pull.filter(|_| !self.known_state().is_over())
    }

    /// Whether the run is known to have opened that pull request.
    pub fn opened_its_pull(&self) -> bool {
        let attempt = self.publication.as_ref();
        self.opened_pull || attempt.is_some_and(PublicationAttempt::opened_it)
    }

    /// Whether the work of the run is on a pull request.
    pub fn is_published(&self) -> bool {
        self.published().is_some()
    }

    /// Whether the run began by settings that have its pull request say what the item and the work are.
    pub fn is_described(&self) -> bool {
        let policy = self.policy.as_ref();
        policy.is_some_and(|policy| policy.settings.describe)
    }

    /// The latest answer that a person reads, while it is not known to stand on the item.
    pub fn unnoted_answer(&self) -> Option<&StepAnswer> {
        let answer = self.progress.run.step_answers().last()?;
        let is_newer = self.noted_answer.is_none_or(|noted| answer.number > noted);
        is_newer.then_some(answer)
    }

    /// Where the run works or worked, or is about to work.
    pub fn place(&self) -> Option<&Workplace> {
        let place = self.progress.run.workplace();
        place.or(self.preparing_tree.as_ref())
    }

    /// Whether the branch at the name that the run gave its own, which stands `at` this commit now, can be the
    /// run's still by what is written down of its deletion. Somebody else can have deleted that one.
    pub fn has_its_branch(&self, at: &CommitSha) -> bool {
        match &self.branch_deletion {
            None => true,
            Some(BranchDeletion::Begun { at: then }) => at == then,
            Some(BranchDeletion::Done) => false,
        }
    }

    /// Whether the run answered and its item is still to be handed to its person: the answer on it, a
    /// hold for the person, and the claim given back.
    pub fn hands_over(&self) -> bool {
        *self.progress.run.state() == State::Answered && !self.told
    }

    /// Where the run stands, as others are told. One that answered counts as at its work until its
    /// item is handed over: nobody could have a run go on that they are told is over.
    pub fn known_state(&self) -> RunState {
        if self.hands_over() {
            RunState::Implementing
        } else {
            self.progress.run.state().plain()
        }
    }

    pub fn stage(&mut self, event: StageEvent) {
        match event {
            StageEvent::Started(metric) => {
                self.interrupt_stage();
                self.stages.push(metric);
            }
            StageEvent::Finished(metric) => {
                if let Some(last) = self.stages.last_mut()
                    && last.result == StageResult::Running
                    && last.stage == metric.stage
                {
                    *last = metric;
                } else {
                    self.stages.push(metric);
                }
            }
        }
    }

    pub fn interrupt_stage(&mut self) {
        if let Some(stage) = self.stages.last_mut()
            && stage.result == StageResult::Running
        {
            stage.result = StageResult::Interrupted;
        }
    }
}

/// Work of a run that its open pull request does not show.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptWork {
    /// The commit the run's branch stood at.
    pub head: CommitSha,
    /// The commit the pull request showed, which the work is on top of.
    pub on: CommitSha,
    /// Whether it is work on what the run was told and had not ended: that is published also when
    /// the agent finds nothing left to do.
    pub owed: bool,
    /// Whether the run brings the base in now, for its person to have on the pull request. That takes
    /// this work along, and no longer does once the run ended without it.
    #[serde(default)]
    pub goes_along: bool,
}

impl KeptWork {
    /// Whether it stays off the pull request until something is added to it.
    pub const fn stays_off(&self) -> bool {
        !self.owed && !self.goes_along
    }
}

/// The wait for the forge's checks on one published commit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CiRecord {
    /// The commit the run published.
    pub head: CommitSha,
    /// The commit the forge made of the published one and the base, which the checks judge since.
    #[serde(default)]
    pub with_base: Option<CommitSha>,
    /// Whether the forge was asked for that merge. It can make it at any time from then on.
    #[serde(default)]
    pub base_asked: bool,
    /// How the last wait ended; none while one goes on.
    pub outcome: Option<CiOutcome>,
    /// How many times refused or cancelled jobs were started again on this commit.
    pub reruns: u32,
    /// The jobs that were, so their old answer no longer counts.
    pub restarted: BTreeSet<u64>,
    /// Whether the repository's comment for this commit is on the pull request.
    pub commented: bool,
}

impl CiRecord {
    pub fn of(head: CommitSha) -> Self {
        Self {
            head,
            with_base: None,
            base_asked: false,
            outcome: None,
            reruns: 0,
            restarted: BTreeSet::new(),
            commented: false,
        }
    }

    /// Follows the checks of `head`, which holds the published commit and the base, from here on.
    pub fn go_on_with(&mut self, head: CommitSha) {
        *self = Self {
            with_base: Some(head),
            ..Self::of(self.head.clone())
        };
    }
}

/// How a wait for the forge's checks ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CiOutcome {
    /// Every check accepted the commit.
    Accepted,
    /// One refused it.
    Refused,
    /// One ended without judging it.
    Interrupted,
    /// They did not all answer in time.
    TimedOut,
    /// The branch is at a commit the run did not publish.
    OtherCommit,
}

/// The forge destination retained across rebases and retries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Destination {
    pub repository: String,
    pub base: String,
}

impl Destination {
    pub fn new(repository: &str, base: &str) -> Self {
        Self {
            repository: repository.to_owned(),
            base: base.to_owned(),
        }
    }

    pub fn matches(&self, repository: &str, base: &str) -> bool {
        self.repository == repository && self.base == base
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkedClaim {
    pub item: ItemId,
    pub issue: Option<ExternalRef>,
    #[serde(with = "time::serde::rfc3339")]
    pub claimed_at: OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(in crate::commands::run) struct RemoteAnswer {
    /// The question turn to which this answer belongs.
    pub turn: u32,
    /// The raw reply. The journal stores it privately before the hold changes.
    pub text: String,
}

/// The trusted settings for an attempt, including the hosts actually selected.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Policy {
    /// The parsed settings, with the run's persisted limits.
    pub settings: RunSettings,
    /// Whether the run's member chose its base when it started, in place of the settings' own. A run
    /// keeps its base either way; a `yw` of before that reads here when it may.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub base_chosen: bool,
    /// The host chosen to implement.
    pub implementer: String,
    /// The host chosen to review.
    pub reviewer: String,
    /// Opaque identities of the isolated profiles used by the selected programs.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub isolations: BTreeMap<String, String>,
}

#[cfg(test)]
pub(in crate::commands::run) mod tests {
    use serde_json::json;
    use yw_domain::run::story::Story;
    use yw_run::{PublicationPhase, Run, Spent, Step};

    use super::*;
    use crate::commands::run::sample::{place, record};

    /// An attempt to publish the change made because of `why`, which got as far as `phase`.
    pub fn attempt(why: &str, phase: PublicationPhase) -> PublicationAttempt {
        let target = json!({
            "run": "r-0123456789ab", "repository": "acme/widgets", "base": "main",
            "branch": "alice/1-work", "head": "b".repeat(40), "items": [1], "issues": [],
            "checks": 1, "story": Story::new("Round the bill", why, &[], &[]),
        });
        PublicationAttempt {
            target: serde_json::from_value(target).unwrap(),
            phase,
        }
    }

    pub fn found() -> PublicationPhase {
        PublicationPhase::Found {
            pull: "acme/widgets#7".parse().unwrap(),
            created: true,
        }
    }

    #[test]
    fn the_story_is_of_the_work_that_the_pull_request_holds() {
        use PublicationPhase::{Create, Push, RetryCreate};
        let earlier = || Some(attempt("Bills were a cent off.", found()));
        let later = |phase| Some(attempt("Bills are rounded twice.", phase));
        let without = Some(attempt("", found()));
        for (publication, standing, why) in [
            (later(Push), None, None),
            (None, earlier(), Some("Bills were a cent off.")),
            (later(Push), earlier(), Some("Bills were a cent off.")),
            (later(Create), earlier(), Some("Bills were a cent off.")),
            (
                later(RetryCreate),
                earlier(),
                Some("Bills were a cent off."),
            ),
            (later(found()), earlier(), Some("Bills are rounded twice.")),
            (without, earlier(), None),
        ] {
            let mut record = record(vec![], true);
            (record.publication, record.standing) = (publication, standing);
            let story = record.published_story();
            let told = story.as_ref().and_then(|story| story.story.why());
            assert_eq!(told, why, "{:?}", record.publication);
        }
    }

    #[test]
    fn an_answer_is_put_on_the_item_only_when_it_is_newer_than_the_one_that_stands_there() {
        let mut answered = record(vec![], true);
        let run = &answered.progress.run;
        let steps = json!([
            {"name": "look", "does": "answer", "instructions": "Say it."},
            {"name": "agreed", "does": "approval"},
        ]);
        let pipeline = json!({"name": "research", "title": "Answers", "steps": steps});
        let said = Step::Explained {
            text: "Each line is rounded by itself.".to_owned(),
            said: None,
        };
        answered.progress.run = [Step::Prepared(place()), said].into_iter().fold(
            Run::new(run.key().clone(), run.item(), run.limits())
                .following(serde_json::from_value(pipeline).unwrap()),
            |run, step| run.after(step, Spent::default()).unwrap(),
        );
        // The second one is an answer that the run went back from.
        for (noted, is_due) in [(None, true), (Some(1), false), (Some(2), false)] {
            answered.noted_answer = noted;
            assert_eq!(answered.unnoted_answer().is_some(), is_due, "{noted:?}");
        }
    }
}
