//! What the commits and the pull request of a run say of its work: the account, the story and the
//! issues they refer to.

use std::collections::BTreeSet;

use yw_domain::review::PrRef;
use yw_domain::run::story::Story;
use yw_run::{Account, Checks, Layout, Looks, SaidView, Workplace, public_story, work_title};
use yw_run_local::{CaptionedView, GhForge, Progress, Rounds, RunSettings};

use super::super::journal::record::Record;
use super::publication::forge_failure;
use crate::failure::Failure;

/// What the pull request may say of the work, where the settings let it, and the story of the change.
/// The story is there whatever the settings say, for those who may read it elsewhere.
pub(super) fn told_of_the_work(
    record: &Record,
    rounds: &Rounds<'_>,
    place: &Workplace,
    checks: &Checks,
) -> (Option<Account>, Option<Story>) {
    let settings = rounds.settings;
    let told = &record.progress;
    let private = rounds.private_directories(place);
    let private: Vec<&str> = private.iter().map(String::as_str).collect();
    let title = work_title(&told.title, &record.title, &private);
    let passed: Vec<String> = checks
        .all()
        .iter()
        .map(|check| check.name.clone())
        .collect();
    let looks = looks_of(told);
    let story = public_story(title, &told.why, &told.changes, &passed, looks, &private);
    let account = settings.describe.then(|| {
        // A journal from before this was written down leaves it to the setting.
        let by_template = told.by_template.unwrap_or(settings.pull_request.template);
        Account::new(
            title,
            &told.summary,
            &told.assumptions,
            passed,
            &private,
            Layout::of(story.as_ref(), by_template),
        )
    });
    (account, story)
}

/// How the change looks at the commit that passed the required checks, which is the one that is
/// published: a picture of any other commit shows other work.
fn looks_of<'a>(told: &'a Progress) -> Looks<'a> {
    let Some(head) = told.run.checked_head() else {
        return Looks::default();
    };
    let shown = |view: &'a CaptionedView| SaidView {
        name: &view.name,
        caption: &view.caption,
        before: told.pictures.before(&view.name).cloned(),
        after: told.pictures.after(&view.name, head),
    };
    Looks {
        views: told.views.iter().map(shown).collect(),
        no_views: &told.no_views,
    }
}

pub(super) fn issue_numbers(
    record: &Record,
    required: bool,
    repository: &str,
) -> Result<Vec<u64>, Failure> {
    let mut numbers = BTreeSet::new();
    for (item, reference) in record
        .primary
        .iter()
        .chain(&record.related)
        .map(|link| (link.item, link.issue.as_ref()))
    {
        let issue = reference
            .filter(|reference| reference.scheme() == "gh")
            .and_then(|reference| PrRef::parse(reference.value()).ok())
            .filter(|reference| reference.repo_path() == repository);
        if let Some(issue) = issue {
            numbers.insert(issue.number());
        } else if required {
            return Err(Failure::refused(
                "run_issue_required",
                format!(
                    "Work item #{item} needs a GitHub issue in {repository} for commit references."
                ),
            ));
        }
    }
    if required && record.primary.is_none() {
        return Err(Failure::refused(
            "run_issue_required",
            "The primary claim has no confirmed GitHub issue.",
        ));
    }
    Ok(numbers.into_iter().collect())
}

pub(super) fn issues_for_run(
    record: &Record,
    settings: &RunSettings,
    forge: &GhForge,
) -> Result<Vec<u64>, Failure> {
    let (repo, _) = forge.target().map_err(forge_failure)?;
    let issues = issue_numbers(record, settings.refs, repo)?;
    if settings.refs {
        for issue in &issues {
            forge.confirm_issue(*issue).map_err(forge_failure)?;
        }
    }
    Ok(issues)
}
