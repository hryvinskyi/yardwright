//! What is published for a team, and what became of publishing and restoring.

use time::OffsetDateTime;
use yw_client::api::{
    BeforeBranch, BranchGround, BranchImpact, CodeCatalogue, CodePublication, CodeRepository,
    CodeTarget, DefaultBranch, RelatedBranch, RelatedWork, TeamAnswer,
};
use yw_code_graph::{Distance, Order, Over};
use yw_code_model::answer::Exploration;
use yw_code_model::names::RelativePath;
use yw_code_model::publication::{Fault, Generation, Moment, Pointer, PublicationState, Target};
use yw_code_model::snapshot::Layer;
use yw_secret::model::shown;

use super::answers::{Beside, exploration};
use super::changes::impact;
use super::state::{coverage, files, synchronised, who};
use super::{Parts, count, gap, view};
use crate::commands::code::team::{
    Outcome, Publications, Published, Publishing, Restoring, Saving, Went, WentBack,
};

/// What a snapshot is published as.
fn target(target: &Target) -> String {
    match target {
        Target::Branch(branch) => shown(branch),
        Target::BaseOf(branch) => format!("the base of {}", shown(branch)),
    }
}

fn pointer(pointer: &Pointer) -> String {
    format!("{} · generation {}", pointer.revision, pointer.generation)
}

/// How a commit stands to a published one, in a sentence.
pub(in crate::commands::code) const fn standing(order: Order) -> &'static str {
    match order {
        Order::Same => "This commit is that one.",
        Order::After => "This commit comes after it.",
        Order::Before => "This commit is an older one, which comes before it.",
        Order::Apart => {
            "This commit went apart from it: each has commits that the other does not have."
        }
        Order::Unknown => {
            "This clone does not have the history between the two, and does not know which is newer."
        }
    }
}

/// How `HEAD` stands to a published commit.
fn head(order: Order, commits: Option<Distance>) -> String {
    let commits = commits.unwrap_or(Distance {
        ahead: 0,
        behind: 0,
    });
    let (ahead, behind) = (
        count(commits.ahead, "commit"),
        count(commits.behind, "commit"),
    );
    match order {
        Order::Same => "HEAD is this commit".to_owned(),
        Order::After => format!("HEAD is {ahead} ahead"),
        Order::Before => format!("HEAD is {behind} behind"),
        Order::Apart => format!("HEAD went apart: {ahead} ahead and {behind} behind"),
        Order::Unknown => "this clone does not know how HEAD stands to it".to_owned(),
    }
}

/// The restored commit that local files lie on.
pub(super) fn over(over: &Over) -> String {
    let published = &over.published;
    let revision = &published.version.revision;
    let generation = match published.version.layer {
        Layer::Published { generation } => format!(", generation {generation}"),
        Layer::Revision | Layer::Staged | Layer::Working | Layer::Other => String::new(),
    };
    let differ = if over.differing == 1 {
        "1 file differs".to_owned()
    } else {
        format!("{} differ", count(over.differing, "file"))
    };
    format!(
        "Over the published {revision} of {}{generation} · {} · {differ}",
        target(&published.target),
        head(over.head, over.commits)
    )
}

pub(super) fn saves(saving: &Saving) -> String {
    format!(
        "The team published {}, from which {} here: yw code restore leaves only such files to read.",
        saving.revision,
        if saving.differing == 1 {
            "1 file differs".to_owned()
        } else {
            format!("{} differ", count(saving.differing, "file"))
        }
    )
}

/// What is published of the repository of a checkout.
pub(super) fn published(told: &mut Parts, side: &Published) {
    let branch = default_branch(&side.branch);
    let heading = format!("Published of {}", side.repository);
    match &side.now {
        None => told.add(&heading, [format!("Nothing of {branch}")]),
        Some(now) => {
            let age = now.at.map(|at| format!(" · {}", ago(at)));
            let lines = [
                format!("{branch} at {}{}", now.revision, age.unwrap_or_default()),
                format!(
                    "generation {} · {}",
                    now.generation,
                    head(now.head, now.commits)
                ),
            ];
            told.add(&heading, lines.into_iter().chain(coverage(&now.coverage)));
        }
    }
    told.add("On their way", side.publications.iter().map(publication));
}

fn default_branch(branch: &DefaultBranch) -> String {
    let name = shown(branch.name.as_str());
    match branch.ground {
        BranchGround::Settings | BranchGround::Forge => name,
        BranchGround::Assumed => {
            format!("{name} (taken for the default branch: nothing names one)")
        }
    }
}

/// How long ago a moment was.
fn ago(at: Moment) -> String {
    let seconds = OffsetDateTime::now_utc()
        .unix_timestamp()
        .saturating_sub(at.0);
    let minutes = u64::try_from(seconds).unwrap_or(0) / 60;
    let age = match (minutes / (24 * 60), minutes / 60) {
        (0, 0) if minutes == 0 => return "just now".to_owned(),
        (0, 0) => count(minutes, "minute"),
        (0, hours) => count(hours, "hour"),
        (days, _) => count(days, "day"),
    };
    format!("{age} ago")
}

pub(in crate::commands::code) fn publishing(done: &Publishing) -> String {
    match done {
        Publishing::Older {
            repository,
            target: branch,
            revision,
            published,
        } => format!(
            "Nothing was published. {} of {repository} is published at {}, which comes after {revision}.\nTo replace it with the older commit all the same, pass --replace.",
            target(branch),
            pointer(published)
        ),
        Publishing::Published { went: done, base } => {
            let base = base.as_ref().map(|base| format!("{}\n", went(base)));
            format!("{}{}", base.unwrap_or_default(), went(done))
        }
    }
}

fn went(done: &Went) -> String {
    let what = format!(
        "{} of {} is published at {} · generation {}",
        target(&done.target),
        done.repository,
        done.revision,
        done.generation
    );
    if done.was_there && done.sent.packs == 0 {
        return format!("{what}\n  It was there already, and nothing was sent.");
    }
    let sent = done.sent;
    let mut told = format!(
        "{what}\n  {} sent, {} KiB; {} held nothing new",
        count(sent.packs, "pack"),
        sent.bytes.div_ceil(1024),
        sent.had
    );
    if let Some(replaced) = &done.replaced {
        let order = if done.out_of_order {
            ", and is not known to come after it"
        } else {
            ""
        };
        told = format!("{told}\n  It replaced {replaced}{order}.");
    }
    told
}

/// How many things keep a snapshot from being published.
pub(in crate::commands::code) fn faults(number: u64) -> String {
    let things = count(number, "thing");
    if number == 1 {
        format!("{things} is missing or does not hold.")
    } else {
        format!("{things} are missing or do not hold.")
    }
}

/// One thing that keeps a snapshot from being published, in a sentence.
pub(in crate::commands::code) fn fault(fault: &Fault) -> String {
    let told = |path: &RelativePath| shown(path.as_str());
    match fault {
        Fault::Pack { kind, place } => {
            format!("Part {place} of the {} did not arrive.", kind.name())
        }
        Fault::Packs { kind } => {
            format!(
                "The {} that arrived are not those that were announced.",
                kind.name()
            )
        }
        Fault::Facts { path, .. } => {
            format!("What was read of {} did not arrive.", told(path))
        }
        Fault::Text { path, .. } => format!("The text of {} did not arrive.", told(path)),
        Fault::Order { path } => {
            format!(
                "The files did not arrive in their order, from {} on.",
                told(path)
            )
        }
        Fault::Rules { path } => format!(
            "{} was read as another language, or by another grammar, than the snapshot says.",
            told(path)
        ),
        Fault::Covered { path } => format!(
            "A build or a program speaks of a state of {} that is not in the snapshot.",
            told(path)
        ),
        Fault::Reference { end } => format!(
            "A build or a program speaks of a use in {} that is not in the snapshot.",
            told(&end.path)
        ),
        Fault::Declaration { end } => format!(
            "A build, a program or a report speaks of a definition in {} that is not in the snapshot.",
            told(&end.path)
        ),
        Fault::Witness { source } => {
            format!(
                "It is not told, or told in two ways, what {} looked at.",
                who(source)
            )
        }
        Fault::Report { report } => {
            format!("The report {report} is said to be of two commits.")
        }
        Fault::Inputs => "The snapshot was made of something else than was announced.".to_owned(),
        Fault::Coverage {
            language,
            files: number,
        } => format!(
            "{} of {language} covered below the level that --require asks for.",
            files(usize::try_from(*number).unwrap_or(usize::MAX))
        ),
    }
}

pub(in crate::commands::code) fn restoring(done: &Restoring) -> String {
    let branch = target(&done.target);
    let what = match &done.outcome {
        Outcome::Restored {
            was_there: false,
            restored,
        } => format!("Restored\n{}", over(restored)),
        Outcome::Restored {
            was_there: true,
            restored,
        } => format!("It was restored before.\n{}", over(restored)),
        Outcome::Unavailable { available: None } => format!(
            "Nothing was restored: nothing is published of {branch} in {}. yw code publish publishes a commit.",
            done.repository
        ),
        Outcome::Unavailable {
            available: Some(available),
        } => {
            let way = if available.is_here {
                format!(
                    "yw code restore --rev {} takes it all the same.",
                    available.revision
                )
            } else {
                "This clone does not have that commit: fetch it, and restore then.".to_owned()
            };
            format!(
                "Nothing was restored: no published commit of {branch} is one that this checkout lies on. Available is {} · generation {}. {way}",
                available.revision, available.generation
            )
        }
    };
    format!("{what}\n\nThe working files: {}", synchronised(&done.local))
}

pub(in crate::commands::code) fn catalogue(catalogue: &CodeCatalogue) -> String {
    let mut told = Parts::new("What is published for the team".to_owned());
    if catalogue.repositories.is_empty() {
        told.say("The code graph of no repository is open to you.");
    }
    for one in &catalogue.repositories {
        told.add(&repository(one), one.targets.iter().flat_map(stands));
        told.add(
            &format!("On their way to {}", one.repository),
            one.publications.iter().map(publication),
        );
    }
    told.end()
}

fn repository(one: &CodeRepository) -> String {
    let mut told = one.repository.to_string();
    told = format!("{told} · default branch {}", default_branch(&one.branch));
    if !one.readable {
        told = format!("{told} · its graph is closed to you");
    }
    if one.texts {
        told = format!("{told} · with texts");
    }
    if one.targets.is_empty() {
        told = format!("{told} · nothing is published");
    }
    told
}

/// A target, its generations, and how it came to them.
fn stands(one: &CodeTarget) -> Vec<String> {
    let mut told = vec![format!(
        "{}  {}",
        target(&one.target),
        pointer(&one.pointer)
    )];
    let now = one.pointer.generation;
    told.extend(one.generations.iter().map(|kept| generation(kept, now)));
    told.extend(one.moves.iter().map(|step| {
        let by = step.by.as_ref().map(|by| format!(" by {by}"));
        let mut line = format!(
            "  {}{}: to generation {}",
            ago(step.at),
            by.unwrap_or_default(),
            step.generation
        );
        if let Some(replaced) = &step.replaced {
            line = format!("{line}, replacing {replaced}");
        }
        if step.back {
            line = format!("{line}, back to an earlier one");
        } else if step.out_of_order {
            line = format!("{line}, which it is not known to come after");
        }
        line
    }));
    told
}

fn generation(kept: &Generation, now: u64) -> String {
    let is_now = if kept.number == now { "  read now" } else { "" };
    let texts = if kept.texts { " · with texts" } else { "" };
    format!(
        "  generation {}  {} · {}{texts}{is_now}",
        kept.number,
        kept.revision,
        count(kept.files, "file")
    )
}

pub(in crate::commands::code) fn publications(told: &Publications) -> String {
    let mut parts = Parts::new(format!("Publications of {}", told.repository));
    if told.publications.is_empty() {
        parts.say("None is on its way.");
    }
    let lines = told.publications.iter().map(publication);
    parts.add("On their way", lines);
    parts.end()
}

fn publication(one: &CodePublication) -> String {
    let by = one.by.as_ref().map(|by| format!(" by {by}"));
    let state = match one.state {
        PublicationState::Receiving => "is being sent".to_owned(),
        PublicationState::Checking => "is being checked".to_owned(),
        PublicationState::Published { generation } => format!("is generation {generation}"),
        PublicationState::Refused { reason } => format!("was turned down: {}", reason.words()),
        PublicationState::Abandoned => "was given up".to_owned(),
        PublicationState::Other => "is in a state this version does not know".to_owned(),
    };
    format!(
        "{}{}  {}  {state}, last touched {}\n    {}",
        target(&one.target),
        by.unwrap_or_default(),
        one.revision,
        ago(one.touched),
        one.id
    )
}

pub(in crate::commands::code) fn went_back(told: &WentBack) -> String {
    format!(
        "{} of {} stands at {} now.\nBefore it stood at {}.",
        target(&told.target),
        told.repository,
        pointer(&told.now),
        pointer(&told.before)
    )
}

/// An answer from published code. `options` are those it was asked with.
pub(in crate::commands::code) fn team_exploration(
    told: &TeamAnswer<Exploration>,
    options: &str,
) -> String {
    let beside = Beside {
        options: Some(options),
        ..Beside::default()
    };
    let answer = exploration(&told.answer, &beside);
    let repository = shown(told.answer.actual.repository.as_str());
    match &told.branch {
        Some(branch) => format!("{repository} · {}\n{answer}", default_branch(branch)),
        None => format!("{repository}\n{answer}"),
    }
}

pub(in crate::commands::code) fn branch_impact(told: &BranchImpact, options: &str) -> String {
    let beside = Beside {
        options: Some(options),
        ..Beside::default()
    };
    let head = format!(
        "{} · {}",
        shown(told.actual.repository.as_str()),
        shown(told.branch.as_str())
    );
    let mut parts = match &told.impact {
        Some(answer) => Parts::new(format!("{head}\n{}", impact(answer, &beside))),
        None => {
            let actual = view(told.actual.layer, &told.actual.revision);
            Parts::new(format!("{head}\n{actual}"))
        }
    };
    match &told.before {
        BeforeBranch::Compared { .. } => {}
        BeforeBranch::DefaultBranch => parts.say(
            "This is the default branch, which is compared with nothing by itself. Pass --base <commit> to compare it with a commit.",
        ),
        BeforeBranch::Missing(missing) => {
            parts.say(
                "The branch was not compared: the commit to compare it with is not published.",
            );
            parts.add("Not known", [gap(&missing.gap)]);
            if let Some(command) = &missing.command {
                parts.say(&format!(
                    "In a checkout of the branch, {} publishes it.",
                    shown(command)
                ));
            }
        }
    }
    if let Some(work) = &told.related {
        related(&mut parts, work);
    }
    parts.end()
}

fn related(told: &mut Parts, work: &RelatedWork) {
    let left_out = (work.left_out > 0).then(|| format!("and {} more", work.left_out));
    let items = work.items.iter().map(meets).chain(left_out);
    told.add("Others work on the same places", items);
    if work.not_compared > 0 {
        let claims = count(work.not_compared, "live claim");
        told.say(&format!(
            "Of {claims} it is not known, or not whole, what the branch changes."
        ));
    }
}

fn meets(one: &RelatedBranch) -> String {
    let repository = one.repository.as_ref().map(|repo| format!(" in {repo}"));
    let mut told = format!(
        "#{}  {}{}",
        one.item,
        shown(one.branch.as_str()),
        repository.unwrap_or_default()
    );
    for place in &one.shared {
        let path = shown(&place.path.to_string());
        told = format!("{told}\n      {}  {path}", place.ground.words());
    }
    if one.more_shared > 0 {
        told = format!("{told}\n      and {}", count(one.more_shared, "more place"));
    }
    told
}
