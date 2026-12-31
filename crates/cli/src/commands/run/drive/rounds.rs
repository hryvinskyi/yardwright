//! The work of the agents: the run's tree, the claim and the issues their commits name, and the rounds
//! until the change goes out or the run stops at something.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use yw_run::{ItemBrief, Spent, State, Step};
use yw_run_local::{
    Agent, Agents, Checker, Environment, Extensions, GhForge, Publisher, PullSaid, Rounds, Stage,
    StageEvent, StageResult, WordPictureFiles,
};

use super::super::super::agents::run_variable;
use super::super::super::item_files;
use super::super::super::journal::record::Record;
use super::super::super::order::{Refusal, places};
use super::super::super::word_pictures;
use super::super::super::words::SaidOnServer;
use super::super::crew::Crew;
use super::super::policy::{
    check_selected_isolations, is_base_chosen, is_reviewed, policy, verify_active_policy,
};
use super::super::prepare::prepare;
use super::super::refusals::unwritable;
use super::super::saved::{begin_stage, checkpoint};
use super::super::stepping::{broken, settle, stepped};
use super::super::telling::{describe, stands_elsewhere};
use super::super::tree::{confirm_slot, owned_tree};
use super::super::{account, claims, publication};
use super::Stretch;
use crate::failure::{Failure, sentence};

/// The agents of a run at their work, and what they have for it.
pub(super) struct AtWork<'a> {
    pub stretch: &'a Stretch<'a>,
    pub crew: &'a Crew<'a>,
    /// Where the change goes, and whose issues its commits name; none for a run that makes no change.
    pub forge: Option<GhForge>,
    pub words: &'a SaidOnServer<'a>,
}

impl AtWork<'_> {
    /// Has them work until the change goes out, or until the run waits or ends before that.
    pub async fn go_on(&self, record: &mut Record) -> Result<(), Failure> {
        let Stretch { caller, ctx, .. } = *self.stretch;
        check_selected_isolations(&self.crew.programs)?;
        if *record.progress.run.state() == State::Preparing
            && record.progress.run.workplace().is_none()
        {
            self.make_its_tree(record).await?;
        }
        if let Some(place) = record.progress.run.workplace() {
            owned_tree(record, &place.tree, ctx)?;
        }
        if record.progress.run.goes_on() {
            // It holds its item. What it does from here, long as it takes, its reports tell.
            caller.begun();
        }
        if record.progress.run.state().is_working() && record.primary.is_none() {
            self.link_its_claim(record).await?;
        }
        let issues = self.issues(record)?;
        self.do_the_rounds(record, &issues).await
    }

    /// Brings the item's files and makes the run's tree, its branch and its claim.
    async fn make_its_tree(&self, record: &mut Record) -> Result<(), Failure> {
        let Stretch {
            connection,
            journal,
            settings,
            caller,
            ctx,
            began,
            ..
        } = *self.stretch;
        let (stop, trees) = (&caller.stop, &self.stretch.trees);
        let (stage, started) = begin_stage(journal, record, Stage::Workspace)?;
        let order = caller.order;
        let brought = item_files::bring(connection, journal, record, stop).await;
        let step = if stop.load(Ordering::Relaxed) {
            Step::Stopped
        } else if let Err(failure) = brought {
            if let Some(order) = order {
                order.because(Refusal::of(&failure, &places(ctx)));
            }
            broken(format!(
                "the item's files could not be copied for its agents ({})",
                failure.code
            ))
        } else {
            prepare(connection, trees, journal, record, settings, order, ctx).await?
        };
        record.stage(StageEvent::Finished(
            stage.finished(started.elapsed(), StageResult::step(&step)),
        ));
        let elapsed = time::Duration::try_from(began.elapsed()).unwrap_or(time::Duration::MAX);
        record.progress.run = stepped(&record.progress.run, step, Spent::time(elapsed));
        if record.progress.run.workplace().is_some() {
            record.preparing_tree = None;
        }
        checkpoint(journal, record)?;
        Ok(())
    }

    /// Writes down the claim that the member already has on the item.
    async fn link_its_claim(&self, record: &mut Record) -> Result<(), Failure> {
        let Stretch {
            connection,
            journal,
            ..
        } = *self.stretch;
        let detail = connection
            .client
            .item(record.item())
            .await
            .map_err(|error| connection.failed(error))?;
        if let Some(claim) = detail
            .claim
            .clone()
            .filter(|claim| claim.holder == connection.me.member.handle)
        {
            record.primary = Some(claims::linked(detail, claim));
            checkpoint(journal, record)?;
        }
        Ok(())
    }

    /// The issues the commits name. A run at work whose issues cannot be told ends.
    fn issues(&self, record: &mut Record) -> Result<Vec<u64>, Failure> {
        let Stretch {
            journal,
            settings,
            caller,
            ..
        } = *self.stretch;
        let stop = &caller.stop;
        let named = match &self.forge {
            Some(forge) => account::issues_for_run(record, settings, forge),
            None => Ok(Vec::new()),
        };
        match named {
            Ok(issues) => Ok(issues),
            Err(error) if record.progress.run.state().is_working() => {
                tracing::debug!(
                    code = error.code,
                    "the run's issue references could not be verified"
                );
                let step = if stop.load(Ordering::Relaxed) {
                    Step::Stopped
                } else {
                    broken("the run's issue references could not be verified".to_owned())
                };
                record.progress.run = settle(&record.progress.run, step);
                checkpoint(journal, record)?;
                Ok(Vec::new())
            }
            Err(_) => Ok(Vec::new()),
        }
    }

    /// The rounds of work, checks and review, until the change is on its way or the run stops at
    /// something.
    async fn do_the_rounds(&self, record: &mut Record, issues: &[u64]) -> Result<(), Failure> {
        let Stretch {
            connection,
            journal,
            settings,
            caller,
            ctx,
            ..
        } = *self.stretch;
        let (stop, trees) = (&caller.stop, &self.stretch.trees);
        let Crew {
            programs,
            environments,
        } = self.crew;
        let key = record.progress.run.key().clone();
        let locations = ctx.locations().ok();
        let own = |name: &str| run_variable(ctx, locations.as_ref(), name);
        let agents = Agents::new(
            Environment::new(&own, &settings.variables),
            Agents::GRACE,
            Arc::clone(stop),
        )
        .with_isolations(&programs.isolations)
        .telling(&**journal.steps());
        let checker = Checker::new(
            Environment::new(&own, &settings.variables),
            Agents::GRACE,
            Arc::clone(stop),
        );
        let extensions = if record.progress.run.pipeline().has_work() {
            Extensions::find(settings, trees, &own).map_err(|error| {
                Failure::config("extension_unusable", sentence(&error.to_string()))
            })?
        } else {
            Extensions::default()
        };
        let checkout = record.checkout.clone();
        let pinned = policy(settings, programs, is_base_chosen(record));
        let reviewed = is_reviewed(record);
        let policy_check = || verify_active_policy(&checkout, &pinned, reviewed, ctx);
        let publisher = self.forge.as_ref().map(|forge| {
            let publisher = Publisher::new(trees, forge).with_policy_check(&policy_check);
            (forge, publisher)
        });
        let records = journal.records();
        let kept = record.kept.as_ref().filter(|kept| kept.stays_off());
        let shown = publication::replaced(record);
        let began_at = kept.map(|kept| kept.head.clone()).or_else(|| shown.clone());
        let home = std::env::home_dir().unwrap_or_default();
        let pull_there = record
            .pull_there()
            .map(|said| (said.title.to_owned(), said.text.to_owned()));
        let rounds = Rounds {
            agents: &agents,
            checker: &checker,
            trees,
            publisher: publisher.as_ref().map(|(_, publisher)| publisher),
            implementer: Agent {
                program: programs.implementer,
                environment: &environments.implementer,
            },
            reviewer: Agent {
                program: programs.reviewer,
                environment: &environments.reviewer,
            },
            settings,
            extensions: &extensions,
            project: connection.key.project.as_str(),
            records: &records,
            stop,
            words: self.words,
            began_at: began_at.as_ref(),
            shown: shown.as_ref(),
            pull_there: pull_there
                .as_ref()
                .map(|(title, text)| PullSaid { title, text }),
            home: &home,
        };
        let files = if record.progress.run.goes_on() {
            item_files::bring(connection, journal, record, stop).await?;
            let run = &record.progress.run;
            let copies = WordPictureFiles::beside(&records);
            copies
                .keep_only(run.word_pictures())
                .map_err(|error| word_pictures::unwritable(&error))?;
            let (client, stopped) = (&connection.client, word_pictures::asked_to(stop));
            word_pictures::bring(client, &key, &copies, run.word_pictures(), stopped).await?;
            // Asked to stop meanwhile, it does no work, and may lack some of them.
            if stop.load(Ordering::Relaxed) {
                None
            } else {
                item_files::at_hand(journal, record)?
            }
        } else {
            None
        };
        let (title, text) = (record.title.clone(), record.text.clone());
        let item = ItemBrief {
            id: record.item(),
            title: &title,
            text: &text,
            files: files.as_ref(),
        };
        // The rounds wait on processes for as long as the run's time; nothing else runs meanwhile.
        while record.progress.run.goes_on() {
            let progress = record.progress.clone();
            record.progress = rounds
                .work_for_publication(
                    &item,
                    progress,
                    settings.referred(issues),
                    &mut |progress, stage| {
                        let is_elsewhere = stands_elsewhere(&record.progress.run, &progress.run);
                        record.progress = progress.clone();
                        if let Some(stage) = stage {
                            record.stage(stage);
                        }
                        journal.write(record)?;
                        if is_elsewhere {
                            journal.note(&describe(record));
                        }
                        Ok(())
                    },
                )
                .map_err(|error| unwritable(&key, &error))?;
            let (Some((forge, publisher)), State::Publishing) =
                (&publisher, record.progress.run.state())
            else {
                break;
            };
            confirm_slot(connection, ctx, record).await?;
            publication::intent(
                connection, journal, record, &rounds, forge, publisher, issues,
            )
            .await?;
            if record.publication.is_some() || *record.progress.run.state() == State::Publishing {
                break;
            }
        }
        Ok(())
    }
}
