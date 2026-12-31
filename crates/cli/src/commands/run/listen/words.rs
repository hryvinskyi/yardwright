//! What a listener says on its terminal of the runs and orders it takes care of.

use super::attendants::{Aim, News};
use super::deletions::DeletionNews;
use super::openers::{TreeAim, TreeNews};
use yw_client::api::RunOrderWork;
use yw_domain::ids::ItemId;
use yw_run::RunKey;

use super::super::order::{Wanted, Word};
use super::Listener;

impl Listener<'_> {
    pub(super) fn say_news(&self, run: &RunKey, news: &News) {
        let went = match news {
            News::Asked => "asks you something; its question is on the item now.".to_owned(),
            News::GoesOn => "goes on with your answer.".to_owned(),
            News::Over(how) => format!("took your answer and is over: {how}."),
            News::Failed(Aim::Ask, why) => {
                format!("has a question that could not be put on the item: {why}")
            }
            News::Failed(Aim::Answer, why) => format!("does not go on with your answer: {why}"),
            News::KeepsItem(why) => format!(
                "took your answer, but its item is not handed over to you: {why} yw run resume {run} finishes that."
            ),
        };
        println!("{}run {run} {went}", of_item(self.desk.item(run)));
    }

    pub(super) fn say_tree_news(&self, run: &RunKey, news: &TreeNews) {
        let left = news.left.iter().map(|path| path.display().to_string());
        let left = left.collect::<Vec<_>>().join(", ");
        let not_all = news.uncleaned.iter().map(|why| format!(" {why}"));
        let not_all: String = not_all.collect();
        let went = match (news.aim, &news.failed) {
            (TreeAim::Open, None) => "has a tree open for you.".to_owned(),
            (TreeAim::Open, Some(why)) => format!("has no tree ready for you: {why}"),
            (TreeAim::Close, None) if left.is_empty() => format!("has your tree removed.{not_all}"),
            (TreeAim::Close, None) => {
                format!(
                    "has your tree removed. Files of removed trees could not be deleted: {left}.{not_all}"
                )
            }
            (TreeAim::Clear, None) if left.is_empty() => {
                format!("has its opened tree removed, since it is over.{not_all}")
            }
            (TreeAim::Clear, None) => {
                format!("has files of removed trees that could not be deleted: {left}.{not_all}")
            }
            (TreeAim::Close | TreeAim::Clear, Some(why)) => format!("keeps your tree: {why}"),
        };
        println!("{}run {run} {went}", of_item(self.desk.item(run)));
    }

    pub(super) fn say_deletion_news(&self, run: &RunKey, news: &DeletionNews) {
        let DeletionNews { failed, uncleaned } = news;
        let mut went = match failed {
            None => "has its work deleted.".to_owned(),
            Some(why) => format!("keeps its work: {why}"),
        };
        if let Some(why) = uncleaned {
            went.push_str(&format!(" {why}"));
        }
        println!("{}run {run} {went}", of_item(self.desk.item(run)));
    }

    pub(super) fn went(&self, wanted: &Wanted, word: &Word) -> String {
        match (wanted, word.in_full()) {
            (Wanted::Start { item, .. }, Some(why)) => not_started(*item, why),
            (Wanted::Stop { run }, Some(why)) => self.not_stopped(run, why),
            (Wanted::Resume { run }, Some(why)) => self.not_resumed(run, why),
            (Wanted::BringInBase { run }, Some(why)) => self.not_brought_in(run, why),
            (Wanted::Publish { run }, Some(why)) => self.not_published(run, why),
            (Wanted::Retarget { run, .. }, Some(why)) => self.not_retargeted(run, why),
            (Wanted::GoOnFrom { run, .. }, Some(why)) => self.not_gone_on_from(run, why),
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
            (Wanted::Publish { run }, None) => format!(
                "{}run {run} has what it left judged and published.",
                of_item(self.desk.item(run))
            ),
            (Wanted::Retarget { run, base }, None) => format!(
                "{}run {run} takes its pull request to {base}.",
                of_item(self.desk.item(run))
            ),
            (Wanted::GoOnFrom { run, head }, None) => format!(
                "{}run {run} goes on from commit {head}.",
                of_item(self.desk.item(run))
            ),
        }
    }

    pub(super) fn not_done(&self, work: &RunOrderWork, why: &str) -> String {
        match work {
            RunOrderWork::Start { item, .. } => not_started(*item, why),
            RunOrderWork::Stop { run } => self.not_stopped(run, why),
            RunOrderWork::Resume { run } => self.not_resumed(run, why),
            RunOrderWork::BringInBase { run } => self.not_brought_in(run, why),
            RunOrderWork::Publish { run } => self.not_published(run, why),
            RunOrderWork::Retarget { run, .. } => self.not_retargeted(run, why),
            RunOrderWork::GoOnFrom { run, .. } => self.not_gone_on_from(run, why),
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

    fn not_published(&self, run: &RunKey, why: &str) -> String {
        format!(
            "{}run {run} does not publish what it left: {why}",
            of_item(self.desk.item(run))
        )
    }

    fn not_retargeted(&self, run: &RunKey, why: &str) -> String {
        format!(
            "{}run {run} leaves the base of its pull request: {why}",
            of_item(self.desk.item(run))
        )
    }

    fn not_gone_on_from(&self, run: &RunKey, why: &str) -> String {
        format!(
            "{}run {run} does not go on from the commits of others: {why}",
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

fn not_started(item: ItemId, why: &str) -> String {
    format!("#{item}: not started: {why}")
}

fn of_item(item: Option<ItemId>) -> String {
    item.map_or_else(String::new, |item| format!("#{item}: "))
}

/// The last line: which `runs`, and which `others` in the words of each, go on here without the listener.
pub(super) fn farewell(runs: &[(RunKey, Option<ItemId>)], others: &[String]) -> String {
    let runs = runs.iter().map(|(run, item)| match item {
        Some(item) => format!("{run} of #{item}"),
        None => run.to_string(),
    });
    let at_work: Vec<String> = runs.chain(others.iter().cloned()).collect();
    if at_work.is_empty() {
        "No longer listening.".to_owned()
    } else {
        format!(
            "No longer listening. Still running here: {}.",
            at_work.join(", ")
        )
    }
}

#[cfg(test)]
#[path = "words_tests.rs"]
mod tests;
