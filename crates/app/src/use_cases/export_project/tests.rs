use std::future::poll_fn;
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::task::Poll;

use async_trait::async_trait;
use time::Duration;

use yw_domain::ids::{ItemId, ProjectId};
use yw_domain::project::Ends;
use yw_domain::tracker::{PASS_HOLD, TrackerPass};

use super::*;
use crate::fakes::{ArchiveCall, ArchiveStep, FakeArchives};
use crate::ports::{StoreResult, Tx};
use crate::use_cases::testing::{Env, START, file_write, set_ends, writes_in};

const NEW_HOME: &str = "https://yw.example.com";

fn slug(text: &str) -> ProjectSlug {
    ProjectSlug::parse(text).unwrap()
}

fn target() -> PathBuf {
    PathBuf::from("/exports/widgets.yw")
}

fn address(text: &str) -> Option<PublicUrl> {
    Some(PublicUrl::parse(text).unwrap())
}

fn disk_full() -> ArchiveError {
    ArchiveError::Io(target(), io::Error::other("no space left on device"))
}

/// A project, and the archives it is exported through.
struct Leaving {
    env: Env,
    archives: Arc<FakeArchives>,
}

impl Leaving {
    async fn new() -> Self {
        let env = Env::new().await;
        let archives = Arc::new(FakeArchives::new(env.fakes.store.clone()));
        Self { env, archives }
    }

    fn over(&self, store: Arc<dyn Store>) -> ExportProject {
        ExportProject::new(store, self.env.deps.clock.clone(), self.archives.clone())
    }

    async fn export(&self, address: Option<PublicUrl>) -> Result<Exported, ExportError> {
        self.export_to(&target(), address).await
    }

    async fn export_to(
        &self,
        file: &Path,
        address: Option<PublicUrl>,
    ) -> Result<Exported, ExportError> {
        self.over(self.env.deps.store.clone())
            .execute(&slug("widgets"), file, address)
            .await
    }

    /// That the refused export left no file, and a project its members write in.
    async fn left_as_it_was(&self, case: &str) {
        assert_eq!(self.archives.files(), Vec::<PathBuf>::new(), "{case}");
        self.env
            .bob_writes(&format!("Written after {case}"))
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn a_project_to_be_deleted_is_kept_before_it_is_exported() {
    let leaving = Leaving::new().await;
    let env = &leaving.env;
    let ends = env.ends(None).await;
    let refused = leaving.export(None).await.unwrap_err();
    assert_eq!(
        refused.to_string(),
        "the project 'widgets' is to be deleted; take that back first, then export it"
    );
    assert_eq!(leaving.archives.files(), Vec::<PathBuf>::new());
    let stored = env.stored().await;
    assert_eq!((stored.moved, stored.ends), (None, Some(ends)));
}

#[tokio::test]
async fn a_project_whose_erasing_began_is_not_exported() {
    let leaving = Leaving::new().await;
    let env = &leaving.env;
    let erasing = Ends {
        erasing_since: Some(env.now()),
        ..Ends::begun(env.now(), None)
    };
    set_ends(&*env.deps.store, env.project, Some(erasing)).await;
    let refused = leaving.export(None).await.unwrap_err();
    assert_eq!(
        refused.to_string(),
        "the project 'widgets' is being erased, so it cannot be exported any more"
    );
    assert_eq!(leaving.archives.files(), Vec::<PathBuf>::new());
}

/// What an export refused for one write in `state` calls it; `None` when it refuses nothing.
fn unsent_as(state: ActionState) -> Option<&'static str> {
    match state {
        ActionState::Queued => Some("1 queued"),
        ActionState::Held => Some("1 held"),
        ActionState::Running => Some("1 running"),
        ActionState::WaitingForToken => Some("1 waiting for a token"),
        ActionState::Unknown => Some("1 unknown"),
        ActionState::Done | ActionState::Failed | ActionState::Blocked | ActionState::Cancelled => {
            None
        }
    }
}

#[tokio::test]
async fn a_write_to_the_tracker_holds_an_export_back_until_it_is_finished() {
    for state in ActionState::ALL {
        let leaving = Leaving::new().await;
        writes_in(&leaving.env, &[state]).await;

        let exported = leaving.export(None).await;

        match unsent_as(state) {
            Some(counted) => {
                let refused = exported.unwrap_err().to_string();
                let counted =
                    format!("the project has 1 write to GitHub that was not sent ({counted}); ");
                assert!(refused.starts_with(&counted), "{state:?}: {refused}");
                leaving.left_as_it_was(state.key()).await;
            }
            None => {
                exported.unwrap();
                assert_eq!(leaving.archives.files(), [target()], "{state:?}");
                let refused = leaving.env.bob_writes("Too late").await.unwrap_err();
                assert_eq!(refused.code(), "project_moved", "{state:?}");
            }
        }
    }
}

#[tokio::test]
async fn the_refusal_counts_the_unsent_writes_by_state_and_says_what_they_wait_for() {
    use ActionState::{Done, Queued, WaitingForToken};
    for (states, sentence) in [
        (
            &[WaitingForToken, Queued, Done, Queued][..],
            "the project has 3 writes to GitHub that were not sent (2 queued, 1 waiting for a token); \
             let the running server finish sending (yw tracker status counts what is left); \
             a write waiting for a token is made once its member stores one with yw tracker token set \
             (yw tracker token status --all shows an admin whose is missing); \
             then export again",
        ),
        (
            &[WaitingForToken][..],
            "the project has 1 write to GitHub that was not sent (1 waiting for a token); \
             a write waiting for a token is made once its member stores one with yw tracker token set \
             (yw tracker token status --all shows an admin whose is missing); \
             then export again",
        ),
        (
            &[Queued][..],
            "the project has 1 write to GitHub that was not sent (1 queued); \
             let the running server finish sending (yw tracker status counts what is left); \
             then export again",
        ),
    ] {
        let leaving = Leaving::new().await;
        writes_in(&leaving.env, states).await;
        let refused = leaving.export(None).await.unwrap_err();
        assert_eq!(refused.to_string(), sentence);
    }
}

/// Has `pass` hold the project from now for `hold`.
async fn holds(env: &Env, pass: TrackerPass, hold: Duration) {
    let mut tx = env.deps.store.begin().await.unwrap();
    let now = env.now();
    let held = tx.take_tracker_lease(env.project, pass, now, now + hold);
    assert!(held.await.unwrap());
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn a_running_pass_holds_an_export_back_until_its_hold_lapses() {
    for pass in TrackerPass::ALL {
        let leaving = Leaving::new().await;
        holds(&leaving.env, pass, PASS_HOLD).await;

        let refused = leaving.export(None).await.unwrap_err();

        assert_eq!(
            refused.to_string(),
            "yw is reading or writing this project's tracker just now; export again in a minute \
             (a pass that was cut off lets go at 00:15:00 UTC at the latest)",
            "{pass:?}"
        );
        leaving.left_as_it_was(pass.key()).await;

        leaving.env.advance(PASS_HOLD);
        leaving.export(None).await.unwrap();
    }
}

#[tokio::test]
async fn of_several_holds_the_refusal_names_the_end_of_the_last() {
    let leaving = Leaving::new().await;
    for (pass, minutes) in [
        (TrackerPass::Worker, 2),
        (TrackerPass::Ingest, 9),
        (TrackerPass::Forge, 5),
    ] {
        holds(&leaving.env, pass, Duration::minutes(minutes)).await;
    }
    let refused = leaving.export(None).await.unwrap_err();
    assert!(
        matches!(refused, ExportError::PassRunning { until } if until == START + Duration::minutes(9)),
        "{refused:?}"
    );
}

/// A store in which a write to the tracker is filed before every transaction but the first, for
/// as long as the project takes changes.
struct FilesBetween {
    store: Arc<dyn Store>,
    project: ProjectId,
    item: ItemId,
    opened: AtomicUsize,
}

impl FilesBetween {
    async fn opening(&self) {
        if self.opened.fetch_add(1, Ordering::SeqCst) == 0 {
            return;
        }
        let mut tx = self.store.begin().await.unwrap();
        let project = tx.project(self.project).await.unwrap().unwrap();
        if project.moved.is_none() {
            file_write(&mut *tx, self.project, self.item).await;
            tx.commit().await.unwrap();
        }
    }
}

#[async_trait]
impl Store for FilesBetween {
    async fn begin(&self) -> StoreResult<Box<dyn Tx>> {
        self.opening().await;
        self.store.begin().await
    }

    async fn read(&self) -> StoreResult<Box<dyn Tx>> {
        self.opening().await;
        self.store.read().await
    }
}

#[tokio::test]
async fn no_write_is_filed_between_the_look_at_the_outbox_and_the_move() {
    let leaving = Leaving::new().await;
    let env = &leaving.env;
    let store = FilesBetween {
        store: env.deps.store.clone(),
        project: env.project,
        item: env.item("gh:acme/widgets#42").await,
        opened: AtomicUsize::new(0),
    };

    leaving
        .over(Arc::new(store))
        .execute(&slug("widgets"), &target(), None)
        .await
        .unwrap();

    let mut tx = env.deps.store.read().await.unwrap();
    let left = tx.unfinished_tracker_actions(env.project).await.unwrap();
    assert_eq!(left, []);
}

#[tokio::test]
async fn the_project_is_frozen_before_it_is_written() {
    let leaving = Leaving::new().await;
    let (store, project) = (leaving.env.deps.store.clone(), leaving.env.project);
    let seen = Arc::new(AtomicBool::new(false));
    let frozen = seen.clone();
    leaving.archives.while_writing(async move {
        let mut tx = store.read().await.unwrap();
        let record = tx.project(project).await.unwrap().unwrap();
        frozen.store(record.moved.is_some(), Ordering::SeqCst);
    });

    leaving.export(None).await.unwrap();

    assert!(seen.load(Ordering::SeqCst));
    assert!(
        leaving
            .archives
            .calls()
            .contains(&ArchiveCall::Write(project))
    );
}

#[tokio::test]
async fn a_later_export_gives_or_keeps_the_address_and_is_marked_later_than_the_one_before() {
    let leaving = Leaving::new().await;
    let mut last = None;
    for (file, since_the_last, given, known) in [
        ("first.yw", Duration::ZERO, None, None),
        (
            "second.yw",
            Duration::ZERO,
            address(NEW_HOME),
            address(NEW_HOME),
        ),
        ("third.yw", Duration::HOUR, None, address(NEW_HOME)),
    ] {
        leaving.env.advance(since_the_last);

        let exported = leaving.export_to(Path::new(file), given).await.unwrap();

        let Moved { at, to } = exported.moved.clone();
        assert_eq!(to, known, "{file}");
        assert!(at >= leaving.env.now(), "{file}: {at}");
        assert!(last.is_none_or(|last| at > last), "{file}: {at} {last:?}");
        assert_eq!(leaving.env.moved().await, Some(exported.moved), "{file}");
        last = Some(at);
    }
}

#[tokio::test]
async fn a_target_that_exists_is_refused_before_anything_is_stored() {
    let leaving = Leaving::new().await;
    leaving.archives.stands(&target());
    let store = &leaving.env.fakes.store;
    store.fail_next_commit();

    let refused = leaving.export(None).await.unwrap_err();

    assert_eq!(
        refused.to_string(),
        "/exports/widgets.yw exists; an export never replaces a file, so name another one or move it away"
    );
    let next = store.begin().await.unwrap().commit().await;
    assert!(next.is_err(), "the export committed nothing");
    leaving.env.bob_writes("Round the totals").await.unwrap();
}

#[tokio::test]
async fn an_export_that_cannot_be_written_leaves_the_project_as_it_was() {
    for step in [ArchiveStep::Write, ArchiveStep::Finish] {
        let leaving = Leaving::new().await;
        leaving.archives.fail(step, disk_full());

        let failed = leaving.export(None).await.unwrap_err();

        assert_eq!(
            failed.to_string(),
            "the file /exports/widgets.yw could not be read or written: no space left on device"
        );
        leaving.left_as_it_was(&format!("{step:?}")).await;
    }
}

/// The sentence of an export that failed on a full disk, of a project that had moved before.
const MOVED_BEFORE: &str = "the file /exports/widgets.yw could not be read or written: no space left on device; \
     the project was marked as moved before this export and still is, so it can only be read here";

#[tokio::test]
async fn a_moved_project_whose_new_export_fails_keeps_its_old_address_and_is_said_to_be_moved_still()
 {
    let leaving = Leaving::new().await;
    leaving.env.move_away(Some(NEW_HOME)).await;
    let before = leaving.env.moved().await;
    leaving.archives.fail(ArchiveStep::Write, disk_full());

    let failed = leaving.export(address("https://yw.example.org")).await;

    assert_eq!(failed.unwrap_err().to_string(), MOVED_BEFORE);
    assert_eq!(leaving.env.moved().await, before);
}

/// Has the project be reopened while it is written.
fn reopened_while_writing(leaving: &Leaving) {
    let (store, project) = (leaving.env.deps.store.clone(), leaving.env.project);
    leaving.archives.while_writing(async move {
        let mut tx = store.begin().await.unwrap();
        tx.set_project_moved(project, None).await.unwrap();
        tx.commit().await.unwrap();
    });
}

/// The sentence of an export that another command overtook.
const OVERTAKEN: &str = "the project was reopened or exported again by another command while it was exported, \
     so this one wrote no file; export it again if no other file of it was written";

#[tokio::test]
async fn a_project_reopened_while_it_is_written_leaves_no_file() {
    let leaving = Leaving::new().await;
    reopened_while_writing(&leaving);

    let refused = leaving.export(None).await.unwrap_err();

    assert_eq!(refused.to_string(), OVERTAKEN);
    leaving.left_as_it_was("a reopening").await;
}

#[tokio::test]
async fn of_two_exports_that_overlap_the_later_one_leaves_the_only_file_of_a_project_still_moved() {
    for (first_fails, sentence) in [(true, disk_full().to_string()), (false, OVERTAKEN.into())] {
        let leaving = Leaving::new().await;
        let later = PathBuf::from("/exports/later.yw");
        let second = leaving.over(leaving.env.deps.store.clone());
        let (archives, file) = (leaving.archives.clone(), later.clone());
        leaving.archives.while_writing(async move {
            second.execute(&slug("widgets"), &file, None).await.unwrap();
            if first_fails {
                archives.fail(ArchiveStep::Write, disk_full());
            }
        });

        let first = leaving.export(None).await;

        let write = leaving.env.bob_writes("Too late").await;
        assert_eq!(
            write.map_err(|refused| refused.code()),
            Err("project_moved"),
            "the first fails: {first_fails}; files: {:?}",
            leaving.archives.files()
        );
        assert_eq!(leaving.archives.files(), [later], "{first_fails}");
        assert_eq!(first.unwrap_err().to_string(), sentence);
    }
}

#[tokio::test]
async fn nothing_is_stored_between_the_last_look_at_the_mark_and_the_naming_of_the_file() {
    let leaving = Leaving::new().await;
    let store = leaving.env.deps.store.clone();
    let opened = Arc::new(AtomicBool::new(true));
    let seen = opened.clone();
    leaving.archives.while_finishing(async move {
        let mut writer = store.begin();
        let polled = poll_fn(|cx| Poll::Ready(writer.as_mut().poll(cx).is_ready())).await;
        seen.store(polled, Ordering::SeqCst);
    });

    leaving.export(None).await.unwrap();

    assert!(!opened.load(Ordering::SeqCst), "a writer had to wait");
}

#[tokio::test]
async fn a_failed_export_takes_back_no_mark_but_its_own() {
    let leaving = Leaving::new().await;
    leaving.env.move_away(Some(NEW_HOME)).await;
    reopened_while_writing(&leaving);
    leaving.archives.fail(ArchiveStep::Write, disk_full());

    let failed = leaving.export(None).await;

    assert!(
        matches!(failed, Err(ExportError::Archive(ArchiveError::Io(..)))),
        "{failed:?}"
    );
    leaving.left_as_it_was("a reopening").await;
}

#[tokio::test]
async fn a_project_that_stays_frozen_by_a_failed_export_is_said_to_be() {
    let leaving = Leaving::new().await;
    let store = leaving.env.fakes.store.clone();
    leaving
        .archives
        .while_writing(async move { store.fail_next_commit() });
    leaving.archives.fail(ArchiveStep::Write, disk_full());

    let failed = leaving.export(None).await.unwrap_err();

    assert_eq!(
        failed.to_string(),
        "the file /exports/widgets.yw could not be read or written: no space left on device; \
         the project is still marked as moved and can only be read here"
    );
    assert!(leaving.env.moved().await.is_some());
}

#[tokio::test]
async fn a_project_that_had_moved_before_is_said_to_be_moved_still_when_its_old_mark_is_not_put_back()
 {
    let leaving = Leaving::new().await;
    leaving.env.move_away(Some(NEW_HOME)).await;
    let store = leaving.env.fakes.store.clone();
    leaving
        .archives
        .while_writing(async move { store.fail_next_commit() });
    leaving.archives.fail(ArchiveStep::Write, disk_full());

    let failed = leaving.export(address("https://yw.example.org")).await;

    assert_eq!(failed.unwrap_err().to_string(), MOVED_BEFORE);
    assert!(leaving.env.moved().await.is_some());
}

#[tokio::test]
async fn a_project_nobody_has_is_not_exported() {
    let leaving = Leaving::new().await;
    let export = leaving.over(leaving.env.deps.store.clone());
    let refused = export.execute(&slug("gadgets"), &target(), None).await;
    assert_eq!(
        refused.unwrap_err().to_string(),
        "there is no project 'gadgets'"
    );
    assert_eq!(leaving.archives.files(), Vec::<PathBuf>::new());
}
