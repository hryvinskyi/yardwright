//! What the run changed, told to the server after each commit: with as many of the lines as the
//! connection carries, and again when the server did not hear it. Neither holds back where the run
//! stands and what it did.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use tokio::sync::watch;

use yw_client::{Client, ClientError};
use yw_domain::commit::CommitSha;
use yw_domain::run::changes::RunChanges;
use yw_run::Workplace;
use yw_run_local::TreeError;

use super::teller::{AGAIN, Deaf, Told, half_over};
use crate::commands::run::journal::Journal;
use crate::commands::run::journal::record::Record;

/// The fewest bytes of lines tried on a slow connection. One that does not carry them carries the
/// names of the files.
const LEAST_LINES: usize = 32 * 1024;

/// How many processes in a row may end before git tells them what the run changed. Then that is given
/// up: git may never tell it, as in a checkout that is gone.
const LAST_TRIES: u32 = 3;

/// How far the server heard what the run changed.
pub(super) struct ToldChanges {
    heard: Option<Through>,
    /// What git said last.
    said: Option<Said>,
    /// How many bytes of lines go at once.
    room: usize,
    /// How often in a row it was not heard, or could not be read.
    missed: usize,
    /// When it is tried again after that.
    again: Option<Instant>,
    /// Whether the run's log says already that the changes cannot be read.
    is_noted: bool,
    /// Whether this process tells nothing more of them: the server takes none from here, or git did
    /// not say them as the work ended.
    is_done: bool,
}

/// What git said the run changed.
struct Said {
    changes: Arc<RunChanges>,
    /// Whether git was asked once the work was over. No commit follows that.
    is_final: bool,
}

/// What the server heard: the work between two commits.
#[derive(Debug, Clone)]
struct Through {
    base: CommitSha,
    head: CommitSha,
    /// How many bytes of its lines were told at most.
    room: usize,
    /// With how many it is worth another try, when lines were left out for the connection's sake.
    wider: Option<usize>,
}

impl Through {
    fn is_of(&self, changes: &RunChanges) -> bool {
        self.base == *changes.base() && self.head == *changes.head()
    }

    /// Whether there is nothing more to hear of `changes`.
    fn is_all(&self, changes: &RunChanges) -> bool {
        self.is_of(changes) && self.wider.is_none()
    }
}

impl ToldChanges {
    pub(super) const fn new() -> Self {
        Self {
            heard: None,
            said: None,
            room: RunChanges::MAX_LINES,
            missed: 0,
            again: None,
            is_noted: false,
            is_done: false,
        }
    }

    /// Until when the changes wait to be told again; `None` when none wait.
    pub(super) const fn put_off(&self) -> Option<Instant> {
        self.again
    }

    /// Has the server hear nothing more of what changed until that is looked at again.
    pub(super) fn let_go(&mut self, journal: &Journal) {
        self.again = None;
        self.missed = 0;
        journal.note_changes(None);
    }

    /// Tells what the run changed when its branch or its base moved since that was told last, or
    /// when it was told with fewer lines than there are. What the server does not hear is put off,
    /// so that the steps go on; once the work is over, nothing is, and git has half of the time that
    /// is left. The work `is_leaving` when it was over before `record` was looked at, and `leaving`
    /// says whether it is by now.
    pub(super) async fn tell(
        &mut self,
        client: &Client,
        journal: &Journal,
        record: &Record,
        is_leaving: bool,
        leaving: &watch::Receiver<Option<Instant>>,
    ) -> Told {
        if !is_leaving && self.again.is_some_and(|again| Instant::now() < again) {
            return Told::All;
        }
        // What is tried now waits no more.
        self.again = None;
        let run = &record.progress.run;
        let Some(place) = run.workplace().filter(|_| !self.is_done) else {
            return Told::All;
        };
        let unheard = journal.unheard_changes();
        let read = match &self.said {
            Some(said) if said.is_final => Ok(Some(Arc::clone(&said.changes))),
            said => {
                let said = said.as_ref().map(|said| Arc::clone(&said.changes));
                let place = place.clone();
                tokio::select! {
                    biased;
                    read = read(record.checkout.clone(), place, said, unheard.is_some()) => read,
                    () = half_over(leaving.clone()) => {
                        Err(TreeError::Unreadable("what the run changed"))
                    }
                }
            }
        };
        let is_over = leaving.borrow().is_some();
        if let Ok(Some(changes)) = &read {
            self.said = Some(Said {
                changes: Arc::clone(changes),
                is_final: is_leaving,
            });
        }
        let heard = self.heard.as_ref();
        let is_news = |changes: &Arc<RunChanges>| !heard.is_some_and(|heard| heard.is_all(changes));
        let changes = match read.map(|changes| changes.filter(is_news)) {
            Ok(Some(changes)) => changes,
            Ok(None) => {
                self.let_go(journal);
                return Told::All;
            }
            Err(error) => {
                if !std::mem::replace(&mut self.is_noted, true) {
                    journal.note(&format!("changes_unreadable {}", error.diagnostic()));
                }
                let ended = unheard.unwrap_or(0);
                if is_over {
                    // Git is as likely to fail the next time, and nobody waits for it.
                    self.is_done = true;
                    journal.note_changes(Some(ended + 1).filter(|ended| *ended < LAST_TRIES));
                } else {
                    journal.note_changes(Some(ended));
                    self.put_off_again();
                }
                return Told::All;
            }
        };
        self.is_noted = false;
        let heard = self.heard.clone().filter(|heard| heard.is_of(&changes));
        if heard.is_none() {
            journal.note_changes(Some(0));
        }
        let room = match heard.as_ref().and_then(|heard| heard.wider) {
            Some(wider) => wider,
            // The names go first when there may be no time for the lines.
            None if is_over && within(&changes, LEAST_LINES) != *changes => 0,
            None => self.room,
        };
        let told = within(&changes, room);
        match client.tell_run_changes(run.key(), &told).await {
            Ok(()) => {
                self.taken(Through {
                    base: changes.base().clone(),
                    head: changes.head().clone(),
                    room,
                    wider: (told != *changes).then(|| self.wider_than(room)),
                });
                journal.note_changes(None);
                Told::Part
            }
            Err(error) => self.missed(journal, &error, room, heard.is_some(), is_over),
        }
    }

    fn taken(&mut self, heard: Through) {
        if heard.room > 0 {
            self.room = heard.room;
        }
        self.heard = Some(heard);
        self.missed = 0;
    }

    /// With how many bytes the lines are tried after `room` was carried: with as many as are thought
    /// to be when that was the names alone, or else with twice as many.
    fn wider_than(&self, room: usize) -> usize {
        if room == 0 && self.room > 0 {
            return self.room;
        }
        (room * 2).clamp(LEAST_LINES, RunChanges::MAX_LINES)
    }

    /// What comes of an `error` in place of an answer to as many lines as `room` holds, when the
    /// server `has_some` of them already or not.
    fn missed(
        &mut self,
        journal: &Journal,
        error: &ClientError,
        room: usize,
        has_some: bool,
        is_over: bool,
    ) -> Told {
        let why = match Deaf::of(error) {
            Deaf::ForNow => {
                tracing::debug!(code = error.code(), "the server did not hear what changed");
                if !has_some {
                    // The server may have taken this in place of what it had, and only its answer is lost.
                    self.heard = None;
                }
                if matches!(error, ClientError::Timeout { .. }) {
                    let half = room / 2;
                    let narrower = if half < LEAST_LINES { 0 } else { half };
                    if let Some(heard) = self.heard.as_mut().filter(|_| has_some) {
                        heard.wider = Some(narrower).filter(|narrower| *narrower > heard.room);
                        return Told::Part;
                    }
                    self.room = narrower;
                }
                if is_over {
                    return Told::Unheard;
                }
                self.put_off_again();
                return Told::All;
            }
            Deaf::ToThisReport => "changes_refused",
            Deaf::ToThisMachine => "changes_unsupported",
            Deaf::Closed(closed) => return Told::Closed(closed),
        };
        journal.note(&format!("{why} {}", error.code()));
        journal.note_changes(None);
        self.is_done = true;
        Told::All
    }

    fn put_off_again(&mut self) {
        self.again = Some(Instant::now() + AGAIN[self.missed.min(AGAIN.len() - 1)]);
        self.missed += 1;
    }
}

/// `changes` with as many bytes of lines as `room` holds.
fn within(changes: &RunChanges, room: usize) -> RunChanges {
    changes.clone().within(room)
}

/// What [`since`] says, asked where git holds nothing else back.
async fn read(
    checkout: PathBuf,
    place: Workplace,
    said: Option<Arc<RunChanges>>,
    is_unheard: bool,
) -> Result<Option<Arc<RunChanges>>, TreeError> {
    tokio::task::spawn_blocking(move || since(&checkout, &place, said, is_unheard))
        .await
        .map_err(|error| TreeError::NotRun(std::io::Error::other(error)))?
}

/// What the work at `place` changes: what git `said` last, while that is of the same commits. Work
/// that has no commit is told, as the change of nothing, once git said another or something
/// `is_unheard`.
fn since(
    checkout: &Path,
    place: &Workplace,
    said: Option<Arc<RunChanges>>,
    is_unheard: bool,
) -> Result<Option<Arc<RunChanges>>, TreeError> {
    // The run is written down with the name of its branch before git makes it.
    let Some(head) = yw_run_local::branch_at(checkout, &place.branch)? else {
        return Ok(None);
    };
    match said {
        Some(said) if *said.base() == place.base && *said.head() == head => Ok(Some(said)),
        None if head == *place.start() && !is_unheard => Ok(None),
        _ => {
            yw_run_local::changes(checkout, &place.base, &head).map(|changes| Some(changes.into()))
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use std::fs;
    use std::os::unix::fs::OpenOptionsExt as _;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use yw_client::ClientOptions;
    use yw_client::private_file::Principal;
    use yw_client::server_url::ServerUrl;
    use yw_client::token::Token;
    use yw_domain::run::changes::FilePatch;
    use yw_domain::run::step::RunStepBody;
    use yw_fake_endpoints::{FakeHttp, HttpAnswer, HttpRequest};
    use yw_run::{RunKey, StartCommit, StepSink, ToldStep};

    use super::*;
    use crate::commands::run::journal::driving::Driving;
    use crate::commands::run::sample::record_at;

    /// A repository with one commit, in which a run works on a branch that is still to be made.
    pub(in super::super) struct Repository {
        dir: tempfile::TempDir,
        place: Workplace,
    }

    impl Repository {
        pub(in super::super) fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let place = Workplace {
                tree: dir.path().join("tree"),
                branch: "alice/1-work".parse().unwrap(),
                base: CommitSha::parse("aaaaaaa").unwrap(),
                from: None,
            };
            let mut new = Self { dir, place };
            new.git(&["init", "-q"]);
            new.place.base = new.commit("First");
            new
        }

        pub(in super::super) fn git(&self, arguments: &[&str]) -> String {
            let who = [
                "-c",
                "user.name=Alice",
                "-c",
                "user.email=alice@example.com",
            ];
            let mut command = std::process::Command::new("git");
            command.arg("-C").arg(self.dir.path());
            let output = command.args(who).args(arguments).output().unwrap();
            assert!(output.status.success(), "git {arguments:?}: {output:?}");
            String::from_utf8(output.stdout).unwrap().trim().to_owned()
        }

        /// Commits a file of that text.
        pub(in super::super) fn commit(&self, text: &str) -> CommitSha {
            self.write("refund.rs", text);
            self.commit_all()
        }

        /// Has git wait for as long as what is returned is kept, whenever it is to say what changed.
        pub(in super::super) fn hang(&self) -> Hanging {
            let attributes = self.dir.path().join(".git/info/attributes");
            fs::create_dir_all(attributes.parent().unwrap()).unwrap();
            let mut command = std::process::Command::new("mkfifo");
            assert!(command.arg(&attributes).status().unwrap().success());
            Hanging { attributes }
        }

        /// Has git find no repository there, or find it again.
        pub(in super::super) fn hide(&self, is_hidden: bool) {
            let [git, away] = [".git", "away"].map(|name| self.dir.path().join(name));
            let (from, to) = if is_hidden { (git, away) } else { (away, git) };
            fs::rename(from, to).unwrap();
        }

        fn write(&self, name: &str, text: &str) {
            fs::write(self.dir.path().join(name), text).unwrap();
        }

        fn commit_all(&self) -> CommitSha {
            self.git(&["add", "--all"]);
            self.git(&["commit", "-q", "--no-gpg-sign", "-m", "Work"]);
            CommitSha::parse(&self.git(&["rev-parse", "HEAD"])).unwrap()
        }

        /// The run that works in it.
        pub(in super::super) fn record(&self) -> Record {
            let checkout = self.dir.path().to_str().unwrap();
            record_at(self.place.clone(), checkout, vec![], true)
        }
    }

    /// A file git reads before it says what changed, and in which nobody writes.
    pub(in super::super) struct Hanging {
        attributes: PathBuf,
    }

    impl Drop for Hanging {
        fn drop(&mut self) {
            let mut write = fs::OpenOptions::new();
            write.write(true).custom_flags(nix::libc::O_NONBLOCK);
            // It opens while a git waits for it, and its end lets one of them go.
            while write.open(&self.attributes).is_ok() {
                std::thread::sleep(Duration::from_millis(2));
            }
            fs::remove_file(&self.attributes).unwrap();
        }
    }

    /// A client of `server` that waits half a second for an answer.
    pub(in super::super) fn client_of(server: &FakeHttp) -> Client {
        let options = ClientOptions {
            timeout: Duration::from_millis(500),
            ..ClientOptions::default()
        };
        let url = ServerUrl::parse(&server.url()).unwrap();
        Client::new(url, Token::parse(&"a".repeat(64)).unwrap(), options).unwrap()
    }

    /// A run whose log and steps are in `dir`, held by this process, with one step the server heard.
    fn journal_in(dir: &Path) -> (Journal, Driving) {
        let key = RunKey::parse("r-0123456789ab").unwrap();
        let journal = Journal::of(dir, &key, Principal::from_env(&|_| None));
        let driving = journal.drive().unwrap().unwrap();
        journal.steps().told(ToldStep {
            agent: None,
            body: RunStepBody::Lost,
        });
        journal.steps().all_heard().unwrap();
        (journal, driving)
    }

    /// What says that the work is over, with so much time left for the server.
    fn over_with(left: Duration) -> watch::Receiver<Option<Instant>> {
        watch::channel(Some(Instant::now() + left)).1
    }

    /// Its branch stands at the work of others, which is no change of the run.
    #[test]
    fn a_run_that_goes_on_in_a_pull_request_tells_nothing_before_its_first_commit() {
        let mut repository = Repository::new();
        repository.git(&["checkout", "-q", "-b", "alice/1-work"]);
        repository.place.from = Some(StartCommit::Shown(repository.commit("Theirs")));
        let since = || since(repository.dir.path(), &repository.place, None, false).unwrap();
        assert_eq!(since(), None);
        let own = repository.commit("Own");
        let told = since().unwrap();
        assert_eq!((told.base(), told.head()), (&repository.place.base, &own));
    }

    #[test]
    fn work_is_told_from_its_first_commit_on_and_told_again_when_nothing_is_left_of_it() {
        let repository = Repository::new();
        let since = |said: Option<&Arc<RunChanges>>, is_unheard| {
            let place = &repository.place;
            since(repository.dir.path(), place, said.cloned(), is_unheard).unwrap()
        };
        let files = |changes: Option<Arc<RunChanges>>| changes.map(|changes| changes.files().len());
        assert_eq!(since(None, false), None, "its branch is still to be made");
        repository.git(&["switch", "-q", "-c", "alice/1-work"]);
        assert_eq!(since(None, false), None, "nothing is committed");
        repository.commit("Second");
        let said = since(None, false).unwrap();
        assert_eq!(files(Some(Arc::clone(&said))), Some(1));
        repository.git(&["reset", "-q", "--hard", repository.place.base.as_str()]);
        assert_eq!(
            files(since(Some(&said), false)),
            Some(0),
            "the work was taken back"
        );
        assert_eq!(since(None, false), None);
        assert_eq!(
            files(since(None, true)),
            Some(0),
            "an earlier process was not heard"
        );
    }

    /// Whether each file was told with its lines, in each request.
    fn lines_told(server: &FakeHttp) -> Vec<Vec<bool>> {
        let told = |request: &HttpRequest| {
            let body: serde_json::Value = serde_json::from_slice(&request.body).unwrap();
            let changes: RunChanges = serde_json::from_value(body["changes"].clone()).unwrap();
            let has_lines = changes
                .files()
                .iter()
                .map(|file| file.patch != FilePatch::LeftOut);
            has_lines.collect()
        };
        server.requests().iter().map(told).collect()
    }

    #[tokio::test]
    async fn a_connection_carries_as_many_lines_as_it_can_and_the_rest_when_it_only_stalled() {
        let (_leave, at_work) = watch::channel(None);
        // Whether the server is too slow for a request, by its number and its length in bytes.
        let is_slow: [fn(usize, usize) -> bool; 3] = [
            |_, length| length > 300_000,
            |number, _| number == 1,
            |_, length| length > 10_000,
        ];
        let (two, one) = ([true, true, false], [true, false, false]);
        let expected = [
            vec![[true; 3], two, one, two],
            vec![[true; 3], two, [true; 3]],
            vec![[true; 3], two, one, [false; 3], one],
        ];
        let repository = Repository::new();
        repository.git(&["switch", "-q", "-c", "alice/1-work"]);
        for name in ["a.txt", "b.txt", "c.txt"] {
            repository.write(name, &"a line\n".repeat(20_000));
        }
        repository.commit_all();
        let record = repository.record();
        for (is_slow, expected) in is_slow.into_iter().zip(expected) {
            let number = AtomicUsize::new(0);
            let server = FakeHttp::responding(Arc::new(move |request: &HttpRequest| {
                let number = number.fetch_add(1, Ordering::Relaxed) + 1;
                let answer = HttpAnswer::new(200, "{}");
                if is_slow(number, request.body.len()) {
                    answer.delayed(Duration::from_secs(30))
                } else {
                    answer
                }
            }))
            .unwrap();
            let dir = tempfile::tempdir().unwrap();
            let (client, (journal, _driving)) = (client_of(&server), journal_in(dir.path()));
            let mut changes = ToldChanges::new();
            for _ in 0..12 {
                changes.again = changes.again.map(|_| Instant::now());
                changes
                    .tell(&client, &journal, &record, false, &at_work)
                    .await;
            }
            assert_eq!(lines_told(&server), expected);
            assert_eq!((changes.put_off(), journal.unheard_changes()), (None, None));
        }
    }

    #[tokio::test]
    async fn when_the_work_is_over_the_names_go_before_the_lines_and_git_says_them_once() {
        // Of each change: how many lines it has, whether the work was over before git was asked and
        // not only by the time it answered, which request the server misses, and what is told.
        let cases = [
            (20_000, true, None, vec![[false], [true]]),
            (20_000, false, None, vec![[false], [true]]),
            (20_000, false, Some(1), vec![[false], [false], [true]]),
            (20, true, None, vec![[true]]),
            (20, true, Some(1), vec![[true], [true]]),
        ];
        let repository = Repository::new();
        repository.git(&["switch", "-q", "-c", "alice/1-work"]);
        for (lines, is_leaving, missed, expected) in cases {
            let number = AtomicUsize::new(0);
            let server = FakeHttp::responding(Arc::new(move |_: &HttpRequest| {
                let number = number.fetch_add(1, Ordering::Relaxed) + 1;
                HttpAnswer::new(if missed == Some(number) { 503 } else { 200 }, "{}")
            }))
            .unwrap();
            let dir = tempfile::tempdir().unwrap();
            let (client, (journal, _driving)) = (client_of(&server), journal_in(dir.path()));
            repository.commit(&format!(
                "{}{expected:?}{is_leaving}",
                "a line\n".repeat(lines)
            ));
            let record = repository.record();
            let leaving = over_with(Duration::from_secs(9));
            let mut changes = ToldChanges::new();
            let mut told = changes
                .tell(&client, &journal, &record, is_leaving, &leaving)
                .await;
            // From here on git says no more than where the branch is, for work that may have gone on
            // after it was asked, and nothing at all otherwise.
            let hanging = (!is_leaving).then(|| repository.hang());
            if is_leaving {
                repository.hide(true);
            }
            while told != Told::All {
                told = changes
                    .tell(&client, &journal, &record, true, &leaving)
                    .await;
            }
            if is_leaving {
                repository.hide(false);
            }
            drop(hanging);
            assert_eq!(lines_told(&server), expected);
            assert_eq!(journal.unheard_changes(), None);
        }
    }

    #[tokio::test]
    async fn a_step_written_while_the_server_takes_the_changes_is_still_to_be_heard() {
        let (_leave, at_work) = watch::channel(None);
        let dir = tempfile::tempdir().unwrap();
        let (journal, _driving) = journal_in(dir.path());
        let working = journal.clone();
        let server = FakeHttp::responding(Arc::new(move |_: &HttpRequest| {
            working.steps().told(ToldStep {
                agent: None,
                body: RunStepBody::Lost,
            });
            HttpAnswer::new(200, "{}")
        }))
        .unwrap();
        let repository = Repository::new();
        repository.git(&["switch", "-q", "-c", "alice/1-work"]);
        repository.commit("Second");
        let (client, record) = (client_of(&server), repository.record());
        let told = ToldChanges::new()
            .tell(&client, &journal, &record, false, &at_work)
            .await;
        assert_eq!((told, journal.unheard_changes()), (Told::Part, None));
        assert!(journal.steps().is_due());
    }

    #[tokio::test]
    async fn a_branch_taken_back_after_the_answer_to_its_last_commit_was_lost_is_told_again() {
        let (_leave, at_work) = watch::channel(None);
        let number = AtomicUsize::new(0);
        let server = FakeHttp::responding(Arc::new(move |_: &HttpRequest| {
            let answer = HttpAnswer::new(200, "{}");
            if number.fetch_add(1, Ordering::Relaxed) == 1 {
                answer.delayed(Duration::from_secs(30))
            } else {
                answer
            }
        }))
        .unwrap();
        let repository = Repository::new();
        repository.git(&["switch", "-q", "-c", "alice/1-work"]);
        let first = repository.commit("Second");
        let record = repository.record();
        let dir = tempfile::tempdir().unwrap();
        let (client, (journal, _driving)) = (client_of(&server), journal_in(dir.path()));
        let mut changes = ToldChanges::new();
        let last = repository.commit("Third");
        for head in [&first, &last, &first] {
            repository.git(&["reset", "-q", "--hard", head.as_str()]);
            changes.again = None;
            changes
                .tell(&client, &journal, &record, false, &at_work)
                .await;
        }
        let head = |request: &HttpRequest| {
            let body: serde_json::Value = serde_json::from_slice(&request.body).unwrap();
            let changes: RunChanges = serde_json::from_value(body["changes"].clone()).unwrap();
            changes.head().clone()
        };
        let told: Vec<_> = server.requests().iter().map(head).collect();
        assert_eq!(told, [first.clone(), last, first]);
        assert_eq!(journal.unheard_changes(), None);
    }

    #[tokio::test]
    async fn git_that_is_cut_off_is_not_asked_again_by_the_same_process() {
        let server = FakeHttp::start(HttpAnswer::new(200, "{}")).unwrap();
        let repository = Repository::new();
        repository.git(&["switch", "-q", "-c", "alice/1-work"]);
        repository.commit("Second");
        let record = repository.record();
        let dir = tempfile::tempdir().unwrap();
        let (client, (journal, _driving)) = (client_of(&server), journal_in(dir.path()));
        let mut changes = ToldChanges::new();
        // The work ended after git was asked.
        let told = changes
            .tell(
                &client,
                &journal,
                &record,
                false,
                &over_with(Duration::ZERO),
            )
            .await;
        assert_eq!((told, changes.put_off()), (Told::All, None));
        let told = changes
            .tell(
                &client,
                &journal,
                &record,
                true,
                &over_with(Duration::from_secs(9)),
            )
            .await;
        assert_eq!((told, server.requests().len()), (Told::All, 0));
        assert_eq!(journal.unheard_changes(), Some(1));
    }

    #[tokio::test]
    async fn changes_git_could_not_read_are_told_later_and_the_steps_go_on_meanwhile() {
        let (_leave, at_work) = watch::channel(None);
        let server = FakeHttp::start(HttpAnswer::new(200, "{}")).unwrap();
        let repository = Repository::new();
        repository.git(&["switch", "-q", "-c", "alice/1-work"]);
        repository.commit("Second");
        let record = repository.record();
        let dir = tempfile::tempdir().unwrap();
        let (client, (journal, _driving)) = (client_of(&server), journal_in(dir.path()));
        let mut changes = ToldChanges::new();
        repository.hide(true);
        for _ in 0..2 {
            changes.again = None;
            let told = changes
                .tell(&client, &journal, &record, false, &at_work)
                .await;
            assert_eq!(told, Told::All);
            assert!(changes.put_off().is_some());
        }
        repository.hide(false);
        let told = changes
            .tell(&client, &journal, &record, false, &at_work)
            .await;
        assert_eq!((told, server.requests().len()), (Told::All, 0), "too early");
        changes.again = Some(Instant::now());
        let told = changes
            .tell(&client, &journal, &record, false, &at_work)
            .await;
        assert_eq!((told, server.requests().len()), (Told::Part, 1));
        let log = journal.log().unwrap();
        assert_eq!(log.matches("changes_unreadable").count(), 1, "{log}");

        // Once git is read again and says nothing new, nothing is left to try.
        let missed = async |changes: &mut ToldChanges| {
            repository.hide(true);
            changes
                .tell(&client, &journal, &record, false, &at_work)
                .await;
            repository.hide(false);
            assert!(changes.put_off().is_some());
        };
        missed(&mut changes).await;
        changes.again = Some(Instant::now());
        let told = changes
            .tell(&client, &journal, &record, false, &at_work)
            .await;
        assert_eq!((told, server.requests().len()), (Told::All, 1));
        assert_eq!((changes.put_off(), journal.unheard_changes()), (None, None));

        // What was put off waits no more when the work is over.
        repository.commit("Third");
        missed(&mut changes).await;
        let told = changes
            .tell(
                &client,
                &journal,
                &record,
                true,
                &over_with(Duration::from_secs(9)),
            )
            .await;
        assert_eq!((told, server.requests().len()), (Told::Part, 2));
    }
}
