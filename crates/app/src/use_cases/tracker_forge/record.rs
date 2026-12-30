//! What a pull request read from the tracker becomes in yw: its end recorded as an outside forge's
//! report records it, once and again only while a claim in review waits for it, with the files a
//! merge changed read first; whether it merges cleanly recorded when that changed, and forgotten
//! once the pull request ended; its new last commit told while it is a pull request of an item, held or
//! done, and is not closed, and told again once a closed one is open; and the pull request kept as it was
//! read, all in one unit.

use std::collections::BTreeSet;

use yw_domain::event::{EventKind, PrHeadChanged};
use yw_domain::paths::RelPath;
use yw_domain::review::PrRef;
use yw_domain::tracker::{PullEnd, end_to_report, kept_report, mergeability_to_tell};

use super::Forge;
use crate::error::AppError;
use crate::ports::{Etag, ForgePull, IssueAt, Read, SeenPull, StoreError, TrackerError};
use crate::use_cases::reader_pass::cursor::{self, Cursor};
use crate::use_cases::reader_pass::{PassRun, StepFault, StepResult};
use crate::use_cases::report_pr_state::PrStateReport;
use crate::use_cases::review::{PrReport, ReportedEnd};
use crate::work::Work;

/// A pull request read alone: its version tag, and whether it merges cleanly.
pub(super) struct ReadAlone {
    /// The version tag of the answer.
    pub(super) etag: Option<Etag>,
    /// Whether it merges cleanly; `None` while the tracker is still working it out.
    pub(super) mergeable: Option<bool>,
}

/// One read of a pull request, to record.
pub(super) struct Seen<'a> {
    /// The pull request as read.
    pub(super) pull: &'a ForgePull,
    /// What reading it alone said, when it was read alone rather than listed.
    pub(super) alone: Option<ReadAlone>,
    /// The place of the listing that read it, to keep in the same unit, when a listing did.
    pub(super) listing: Option<(&'a str, Cursor)>,
}

impl Forge {
    /// Records what `seen` says, as the module says, in one unit after every read it needs.
    pub(super) async fn record(&self, run: &mut PassRun<'_>, seen: Seen<'_>) -> StepResult {
        let pull = seen.pull;
        let pr = pr_of(pull)?;
        let (stored, waited_for, head_changed) = {
            let mut read = self.store.read().await?;
            let stored = read
                .forge_pull(run.project, &pull.repo, pull.number)
                .await?;
            let claims = read.claims(run.project).await?;
            let waited_for = claims.iter().any(|claim| claim.state.records(&pr));
            let known = stored.as_ref().map(|stored| &stored.pull);
            let head_changed =
                counts_anew(pull, known) && read.is_an_items_pull(run.project, &pr).await?;
            (stored, waited_for, head_changed)
        };
        let reported = stored.as_ref().and_then(|stored| stored.reported);
        let told = stored.as_ref().and_then(|stored| stored.mergeable_told);
        let to_report = end_to_report(pull.end, reported, waited_for);
        let files = match to_report {
            Some(PullEnd::Merged) => self.files(run, pull).await?,
            Some(PullEnd::Closed) | None => None,
        };
        let to_tell = match &seen.alone {
            Some(alone) if pull.end.is_none() => mergeability_to_tell(alone.mergeable, told),
            _ => None,
        };
        let mut work = Work::begin_unattended(&*self.store, run.project).await?;
        if head_changed {
            let changed = EventKind::PrHeadChanged(PrHeadChanged {
                pr: pr.clone(),
                head: pull.head_sha.clone(),
            });
            work.record(self.clock.now(), changed).await?;
        }
        if let Some(end) = to_report {
            let report = PrReport {
                pr: pr.clone(),
                end: reported_end(pull, end, files),
            };
            self.merges.apply(&mut work, run.settings, report).await?;
        }
        if let Some(mergeable) = to_tell {
            let report = PrStateReport {
                pr,
                mergeable,
                head: pull.own_branch(),
            };
            self.states
                .apply(&mut work, Some(run.settings), report)
                .await?;
        }
        let etag = match seen.alone {
            Some(alone) => alone.etag,
            None => stored.as_ref().and_then(|stored| stored.etag.clone()),
        };
        let kept = SeenPull {
            pull: pull.clone(),
            etag,
            reported: to_report.or_else(|| kept_report(pull.end, reported)),
            mergeable_told: match pull.end {
                Some(_) => None,
                None => to_tell.or(told),
            },
            recorded: pull.end.is_none() && stored.is_some_and(|stored| stored.recorded),
        };
        work.put_forge_pull(run.project, &kept).await?;
        if let Some((source, place)) = &seen.listing {
            cursor::keep(&mut work, source, place, self.clock.now()).await?;
        }
        work.commit(&*self.notifier).await?;
        Ok(())
    }

    /// The paths a merged pull request changed, read under the reader's token; `None`, and kept as
    /// a read not answered, when the tracker did not answer, so the merge is recorded without
    /// them.
    async fn files(
        &self,
        run: &mut PassRun<'_>,
        pull: &ForgePull,
    ) -> Result<Option<BTreeSet<RelPath>>, StepFault> {
        let at = IssueAt {
            repo: pull.repo.clone(),
            number: pull.number,
        };
        match self.reads.pull_files(&run.token, &at).await {
            Ok(read) => {
                run.spent(read.allowance);
                Ok(Some(
                    read.value
                        .iter()
                        .filter_map(|path| RelPath::parse(path).ok())
                        .collect(),
                ))
            }
            Err(error @ (TrackerError::TokenRefused(_) | TrackerError::RateLimited { .. })) => {
                Err(error.into())
            }
            Err(error) => {
                tracing::warn!(error = %error, pull = %pr_text(pull), "the files of a merged pull request could not be read");
                run.could_not_read(format!("files {}", pr_text(pull)));
                Ok(None)
            }
        }
    }
}

/// Whether the last commit of `pull` is one that an outcome of a check was not held against before,
/// when `known` is the pull request as it was read last: it is another commit, or the pull request was
/// closed, as the commit of a closed one counts for nothing.
fn counts_anew(pull: &ForgePull, known: Option<&ForgePull>) -> bool {
    let counted = known.filter(|known| known.end != Some(PullEnd::Closed));
    pull.end != Some(PullEnd::Closed)
        && counted.map(|known| &known.head_sha) != Some(&pull.head_sha)
}

/// How a report names `end`, the end of `pull`.
fn reported_end(pull: &ForgePull, end: PullEnd, files: Option<BTreeSet<RelPath>>) -> ReportedEnd {
    match end {
        PullEnd::Merged => ReportedEnd::Merged {
            base: pull.base_ref.clone(),
            merged_at: pull.merged_at.unwrap_or(pull.updated_at),
            files,
            head: pull.own_branch(),
        },
        PullEnd::Closed => ReportedEnd::Closed,
    }
}

/// `owner/name#number`.
fn pr_text(pull: &ForgePull) -> String {
    format!("{}#{}", pull.repo, pull.number)
}

/// The pull request as a claim records it.
pub(super) fn pr_of(pull: &ForgePull) -> Result<PrRef, AppError> {
    PrRef::parse(&pr_text(pull)).map_err(|_| {
        AppError::Store(StoreError::Corrupt {
            what: format!(
                "pull request {} is not written owner/name#number",
                pr_text(pull)
            ),
        })
    })
}

/// What the tracker answered a read or a write of one of the things a step goes through, kept as
/// spent: its value, or `None` when the tracker did not answer it, which is kept by name as `what`
/// and leaves only that one thing for the next pass. A refused token or a spent allowance stops
/// the step.
pub(super) fn answered<T>(
    run: &mut PassRun<'_>,
    what: impl FnOnce() -> String,
    result: Result<Read<T>, TrackerError>,
) -> Result<Option<T>, StepFault> {
    match result {
        Ok(read) => {
            run.spent(read.allowance);
            Ok(Some(read.value))
        }
        Err(error @ (TrackerError::TokenRefused(_) | TrackerError::RateLimited { .. })) => {
            Err(error.into())
        }
        Err(error) => {
            let what = what();
            tracing::warn!(error = %error, what, "the tracker did not answer a read of the forge");
            run.could_not_read(what);
            Ok(None)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use time::Duration;

    use yw_domain::commit::CommitSha;
    use yw_domain::ids::ItemId;
    use yw_domain::tracker::{IssueNumber, TrackerRepo};

    use super::super::TrackerForgePass;
    use super::*;
    use crate::ports::PullRead;
    use crate::use_cases::testing::Env;
    use crate::use_cases::testing::credentials::MadeUpTokens;
    use crate::use_cases::{ClaimItem, ClaimItemInput, Complete, StartReview, StartReviewInput};

    /// Pull request 7 stands at `end` on the tracker and conflicts with its base, and the forge
    /// reads it.
    async fn read_at(env: &Env, end: Option<PullEnd>) {
        read_with_head(env, "a1b2c3d4", end).await;
    }

    /// The same with its last commit, `head`.
    async fn read_with_head(env: &Env, head: &str, end: Option<PullEnd>) {
        env.advance(Duration::minutes(5));
        let repo = TrackerRepo::parse("acme/widgets").unwrap();
        env.fakes.forge.put_pull(PullRead {
            pull: ForgePull {
                repo: repo.clone(),
                number: IssueNumber::new(7).unwrap(),
                title: None,
                end,
                draft: false,
                merged_at: None,
                updated_at: env.now(),
                author: None,
                head_ref: "bob/refunds".to_owned(),
                head_sha: CommitSha::parse(head).unwrap(),
                head_repo: Some(repo),
                base_ref: "main".to_owned(),
            },
            mergeable: Some(false),
        });
        let report = TrackerForgePass::under(&env.deps, Arc::new(MadeUpTokens(|| Ok(Some(1)))))
            .execute()
            .await
            .unwrap();
        assert!(report.failed.is_empty(), "{:?}", report.failed);
    }

    /// An item bob holds, in a project whose tracker was read.
    async fn held(env: &Env) -> ItemId {
        let item = env.item("gh:acme/widgets#1").await;
        ClaimItem::new(&env.deps)
            .execute(
                &env.bob.actor,
                ClaimItemInput {
                    branches: Default::default(),
                    item,
                    session: env.bob.session,
                    areas: Vec::new(),
                    wide: None,
                    kind: None,
                },
            )
            .await
            .unwrap();
        env.read_the_tracker().await;
        item
    }

    /// Bob records pull request 7 on his claim of `item`.
    async fn record_pull(env: &Env, item: ItemId) {
        let input = StartReviewInput {
            item,
            pr: PrRef::parse("acme/widgets#7").unwrap(),
            more: false,
            head: None,
        };
        StartReview::new(&env.deps)
            .execute(&env.bob.actor, input)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn a_new_last_commit_of_a_pull_request_is_told_once_while_it_is_an_items_and_not_closed()
    {
        let env = Env::new().await;
        let item = held(&env).await;
        let told = async || {
            let events = env.events().await;
            let kinds = events.iter().map(|event| event.kind.name());
            kinds.filter(|name| *name == "pr_head_changed").count()
        };
        read_with_head(&env, "a1b2c3d4", None).await;
        assert_eq!(told().await, 0, "nobody's work");
        record_pull(&env, item).await;
        for (head, expected) in [("a1b2c3d4", 0), ("b0b0b0b0", 1), ("b0b0b0b0", 1)] {
            read_with_head(&env, head, None).await;
            assert_eq!(told().await, expected, "{head}, on bob's claim");
        }
        Complete::new(&env.deps)
            .execute(&env.bob.actor, item)
            .await
            .unwrap();
        for (head, end, expected) in [
            ("c1c1c1c1", None, 2),
            ("d1d1d1d1", Some(PullEnd::Closed), 2),
            ("d1d1d1d1", None, 3),
            ("e1e1e1e1", Some(PullEnd::Merged), 4),
        ] {
            read_with_head(&env, head, end).await;
            assert_eq!(told().await, expected, "{head} {end:?}, of work done");
        }
    }

    #[tokio::test]
    async fn a_conflict_told_before_a_close_is_told_again_once_the_pull_request_is_reopened() {
        let env = Env::new().await;
        let item = held(&env).await;
        let recorded = || record_pull(&env, item);
        let conflicts = || async {
            env.kinds_after(0)
                .await
                .iter()
                .filter(|kind| matches!(kind, EventKind::PrStateReported(_)))
                .count()
        };
        recorded().await;
        for _ in 0..2 {
            read_at(&env, None).await;
        }
        assert_eq!(conflicts().await, 1, "told once while it is open");
        read_at(&env, Some(PullEnd::Closed)).await;
        recorded().await;
        read_at(&env, None).await;
        assert_eq!(conflicts().await, 2);
    }
}
