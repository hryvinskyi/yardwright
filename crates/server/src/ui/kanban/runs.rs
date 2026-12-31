//! The managed runs in the window of an item.

use serde::Serialize;
use time::OffsetDateTime;

use yw_app::ports::{PictureStand, PictureStands};
use yw_app::use_cases::MarkedRun;
use yw_domain::commit::CommitSha;
use yw_domain::handle::Handle;
use yw_domain::run::drift::PullDrift;
use yw_domain::run::listener::RunMachine;
use yw_domain::run::marks::{RunName, RunNote, SessionNames};
use yw_domain::run::pipeline::PipelinePlace;
use yw_domain::run::sessions::RunSessions;
use yw_domain::run::spending::RunSpending;
use yw_domain::run::start_point::Began;
use yw_domain::run::story::PublishedStory;
use yw_domain::run::view::{After, Picture, ShownView};
use yw_domain::run::{KeptSteps, RunKey, RunReason, RunStanding};

use crate::ui::files::picture_href;
use crate::ui::links::{LinkContext, PersonView, PullRequestView};
use crate::ui::moments::{Moment, moment};
use crate::ui::run_marks::MarksView;

/// What is kept of what a run did, step by step.
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum StepsView {
    /// Its machine sent none.
    None,
    /// What it did, or its beginning when it did more than is kept of one run.
    Kept,
    /// It was kept, and is gone: its date passed, or the project moved here without it.
    Removed,
}

impl StepsView {
    fn of(steps: &KeptSteps) -> Self {
        match steps {
            KeptSteps { removed: true, .. } => Self::Removed,
            KeptSteps { through: 0, .. } => Self::None,
            _ => Self::Kept,
        }
    }
}

/// Why a page has no picture to show, though the story names one.
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum MissingView {
    /// Its machine did not send it yet.
    Awaited,
    /// The project's files left no room for it.
    NoRoom,
    /// It was kept, and went at its date.
    Old,
}

/// Where a picture is, or why it is nowhere.
#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
enum PlaceView {
    Address(String),
    Missing(MissingView),
}

/// A picture of the change.
#[derive(Debug, Serialize)]
struct PictureView {
    #[serde(flatten)]
    place: PlaceView,
    /// Its sides in pixels, so that a page keeps the room for it.
    width: u32,
    height: u32,
    /// The commit it was made of.
    commit: CommitSha,
}

impl PictureView {
    fn of(picture: &Picture, run: &RunKey, stands: &PictureStands) -> Self {
        let sha256 = picture.sha256();
        let place = match stands.get(sha256) {
            Some(PictureStand::Kept) => PlaceView::Address(picture_href(run, sha256)),
            Some(PictureStand::NoRoom) => PlaceView::Missing(MissingView::NoRoom),
            Some(PictureStand::Old) => PlaceView::Missing(MissingView::Old),
            None => PlaceView::Missing(MissingView::Awaited),
        };
        let size = picture.size();
        Self {
            place,
            width: size.width,
            height: size.height,
            commit: picture.commit().clone(),
        }
    }
}

/// How something looks after the change, or why nobody has a picture of that.
#[derive(Debug, Serialize)]
#[serde(untagged)]
enum AfterView {
    Picture(PictureView),
    Nothing { reason: String },
}

/// Something the change makes look different.
#[derive(Debug, Serialize)]
struct ViewView {
    name: String,
    caption: String,
    /// How it looked before; `None` when it is new.
    before: Option<PictureView>,
    after: AfterView,
}

impl ViewView {
    fn of(view: &ShownView, run: &RunKey, stands: &PictureStands) -> Self {
        let picture = |picture: &Picture| PictureView::of(picture, run, stands);
        Self {
            name: view.name().to_string(),
            caption: view.caption().to_owned(),
            before: view.before().map(picture),
            after: match view.after() {
                After::Picture(after) => AfterView::Picture(picture(after)),
                After::Missing(reason) => AfterView::Nothing {
                    reason: reason.clone(),
                },
            },
        }
    }
}

/// What the change a run published is about, as plain text and pictures.
#[derive(Debug, Serialize)]
struct StoryView {
    /// The change in one line; empty when nobody named it.
    title: String,
    /// Why it is made.
    why: Option<String>,
    /// What a person who uses the project gets, one thing each.
    changes: Vec<String>,
    /// The names of the checks that passed, the first ones when there are many.
    checks: Vec<String>,
    /// How many checks passed beyond those named.
    more_checks: u32,
    /// Whether members other than the one who runs the work read it too.
    shared: bool,
    /// The pull request that holds the change.
    pull: PullRequestView,
    /// What it makes look different; absent when the story shows nothing.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    views: Vec<ViewView>,
    /// Why it shows nothing; absent when nobody said.
    #[serde(skip_serializing_if = "Option::is_none")]
    no_views: Option<String>,
}

impl StoryView {
    fn of(
        published: &PublishedStory,
        run: &RunKey,
        stands: &PictureStands,
        links: &LinkContext,
    ) -> Self {
        let story = &published.story;
        Self {
            title: story.title().to_owned(),
            why: story.why().map(str::to_owned),
            changes: story.changes().to_vec(),
            checks: story.checks().to_vec(),
            more_checks: story.more_checks(),
            shared: published.shared,
            pull: PullRequestView::of(&published.pull, None, None, links),
            views: (story.views().iter())
                .map(|view| ViewView::of(view, run, stands))
                .collect(),
            no_views: story.no_views().map(str::to_owned),
        }
    }
}

/// A run in the window of an item.
#[derive(Debug, Serialize)]
pub(super) struct RunView {
    /// Its key.
    run: RunKey,
    /// Who runs it.
    holder: PersonView,
    /// Whether that is the viewer.
    mine: bool,
    /// The name its member gave it.
    name: Option<RunName>,
    /// What its member keeps of it; only they are told.
    marks: Option<MarksView>,
    /// Their note about it; only they are told.
    note: Option<RunNote>,
    /// Where it stands.
    #[serde(flatten)]
    standing: RunStanding,
    /// The step of its pipeline it stands on; `None` when it follows the usual order.
    pipeline: Option<PipelinePlace>,
    /// Why it stopped or waits; only its own member is told.
    reason: Option<RunReason>,
    /// The machine it works on; only its own member is told.
    machine: Option<RunMachine>,
    /// What it took so far; only its own member is told.
    spending: Option<RunSpending>,
    /// Its sessions, and which one it works in; only its own member is told.
    sessions: Option<RunSessions>,
    /// What it was started with; only its own member is told. `None` for a run of a `yw` that does not
    /// say it.
    began: Option<Began>,
    /// How its open pull request differs from what it knows of it; only its own member is told. `None`
    /// when nothing differs.
    drift: Option<PullDrift>,
    /// The names its member gave to those sessions, by their numbers; only they are told.
    session_names: Option<SessionNames>,
    /// The story of the change it published; only its own member is told one that is not shared.
    story: Option<StoryView>,
    /// When it was first reported.
    started_at: Moment,
    /// When it was over; `None` while it goes on.
    ended_at: Option<Moment>,
    /// What is kept of what it did; only its own member is told.
    steps: Option<StepsView>,
}

/// The `runs`, as `viewer` sees them at `now`, with the links of `links`.
pub(super) fn shown(
    runs: &[MarkedRun],
    viewer: &Handle,
    links: &LinkContext,
    now: OffsetDateTime,
) -> Vec<RunView> {
    runs.iter()
        .map(|MarkedRun { named, marks }| RunView {
            run: named.run.run.clone(),
            holder: PersonView::of(&named.holder),
            mine: named.holder == *viewer,
            name: marks.name.clone(),
            marks: (named.holder == *viewer).then(|| MarksView::of(marks, named.run.turn())),
            note: marks.note.clone(),
            standing: named.run.report.standing,
            pipeline: named.run.report.pipeline.clone(),
            reason: named.run.report.reason.clone(),
            machine: named.run.report.machine.clone(),
            spending: named.run.report.spending,
            sessions: named.run.report.sessions.clone(),
            began: named.run.report.began.clone(),
            drift: named.run.report.drift.clone(),
            session_names: (named.run.report.sessions.as_ref())
                .map(|sessions| marks.session_names.shown_with(sessions)),
            story: (named.run.report.story.as_ref())
                .map(|story| StoryView::of(story, &named.run.run, &named.pictures, links)),
            started_at: moment(named.run.started_at, now),
            ended_at: named.run.ended_at.map(|at| moment(at, now)),
            steps: (named.holder == *viewer).then(|| StepsView::of(&named.run.steps)),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::{Value, json};

    use yw_domain::forge::ForgeRegistry;
    use yw_domain::hot_rule::HotRuleRegistry;
    use yw_domain::ref_scheme::RefSchemeRegistry;
    use yw_domain::review::PrRef;
    use yw_domain::run::story::Story;
    use yw_domain::run::view::{PictureDigest, PngSize, ViewName};
    use yw_domain::settings::{ProjectSettings, SettingsDocument};

    use super::*;

    fn digest(digit: char) -> PictureDigest {
        PictureDigest::parse(&digit.to_string().repeat(64)).unwrap()
    }

    fn picture(digit: char) -> Picture {
        let size = PngSize {
            width: 8,
            height: 6,
        };
        let commit = CommitSha::parse("abc1234").unwrap();
        Picture::new(digest(digit), size, 100, commit).unwrap()
    }

    fn view(name: &str, before: Option<char>, after: After) -> ShownView {
        ShownView::new(
            ViewName::parse(name).unwrap(),
            "",
            before.map(picture),
            after,
        )
    }

    /// What a page is told of the story with these views, or with why there are none.
    fn told(views: Vec<ShownView>, no_views: &str) -> Value {
        let story = Story::new("Round the bill", "Cents get lost.", &[], &[]).unwrap();
        let published = PublishedStory {
            story: story.with_views(views, no_views),
            pull: PrRef::parse("acme/widgets#7").unwrap(),
            shared: true,
        };
        let stands = PictureStands::from([
            (digest('a'), PictureStand::Kept),
            (digest('b'), PictureStand::NoRoom),
            (digest('c'), PictureStand::Old),
        ]);
        let rules = HotRuleRegistry::standard();
        let settings = ProjectSettings::parse(&SettingsDocument::default(), &rules);
        let links = LinkContext::new(
            settings.unwrap(),
            Arc::new(RefSchemeRegistry::standard()),
            Arc::new(ForgeRegistry::standard()),
            [],
        );
        let run = RunKey::parse("r-0123456789ab").unwrap();
        serde_json::to_value(StoryView::of(&published, &run, &stands, &links)).unwrap()
    }

    #[test]
    fn a_side_of_a_view_has_an_address_or_says_why_there_is_no_picture() {
        let views = vec![
            view("cart", Some('a'), After::Picture(picture('b'))),
            view("list", Some('c'), After::Picture(picture('d'))),
            view(
                "bill",
                None,
                After::Missing("The command failed".to_owned()),
            ),
        ];
        let story = told(views, "");
        let address = format!("/ui/runs/r-0123456789ab/pictures/{}", "a".repeat(64));
        let missing =
            |why: &str| json!({"width": 8, "height": 6, "commit": "abc1234", "missing": why});
        assert_eq!(
            story["views"],
            json!([
                {
                    "name": "cart",
                    "caption": "cart",
                    "before": {"address": address, "width": 8, "height": 6, "commit": "abc1234"},
                    "after": missing("no_room"),
                },
                {
                    "name": "list",
                    "caption": "list",
                    "before": missing("old"),
                    "after": missing("awaited"),
                },
                {
                    "name": "bill",
                    "caption": "bill",
                    "before": null,
                    "after": {"reason": "The command failed"},
                },
            ])
        );
        assert_eq!(story.get("no_views"), None);
        let nothing = told(Vec::new(), "Only a log line changed");
        assert_eq!(nothing["no_views"], "Only a log line changed");
        assert_eq!(nothing.get("views"), None);
    }

    #[test]
    fn steps_that_were_kept_and_are_gone_are_told_from_steps_never_sent() {
        for (through, removed, said) in
            [(0, false, "none"), (3, false, "kept"), (3, true, "removed")]
        {
            let steps = KeptSteps {
                through,
                weight: 0,
                full: false,
                removed,
            };
            let told = serde_json::to_value(StepsView::of(&steps)).unwrap();
            assert_eq!(told, said, "{steps:?}");
        }
    }
}
