//! The project's commands that clean up after the tree of a run, before it goes.

use std::process::Child;

use yw_domain::worktree::WorktreeName;

use super::checks::append;
use super::diagnostics::{pool_files, prepared_slot, settings};
use super::*;

/// The request by which a run says that it still works in its worktree of the pool.
pub(super) const BEAT: &str = "/v1/worktrees/beat";

/// Has `command`, called `name`, clean up after every tree.
fn cleans_up(lab: &Lab, name: &str, command: &str) {
    let row = format!("[[run.clean_up]]\nname = '{name}'\ncommand = '''{command}'''\n");
    append(lab, &row);
}

/// How the lab's only run stands with its tree.
fn cleanup(lab: &Lab) -> String {
    let told = text(&lab.yw(&["run", "status", "--json"]).stdout);
    let told: Value = serde_json::from_str(&told).unwrap();
    told[0]["cleanup"].as_str().unwrap().to_owned()
}

pub(super) fn log(lab: &Lab, key: &str) -> String {
    text(&lab.yw(&["run", "log", key]).stdout)
}

/// A run of `item` at its work, and its key.
pub(super) fn begun(lab: &Lab, item: &str) -> (Child, String) {
    let mut running = lab
        .process(&["run", item])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut first = String::new();
    let mut out = BufReader::new(running.stdout.take().unwrap());
    out.read_line(&mut first).unwrap();
    // It goes on printing, so the pipe stays open.
    running.stdout = Some(out.into_inner());
    (running, Lab::key_in(&first))
}

/// Waits for what the process at its work has to come to.
pub(super) fn wait_until(running: &mut Child, what: &str, mut is_so: impl FnMut() -> bool) {
    let waited = Instant::now();
    while !is_so() {
        assert!(running.try_wait().unwrap().is_none(), "over before: {what}");
        assert!(waited.elapsed() < Duration::from_secs(60), "not: {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

pub(super) fn wait_until_over(running: &mut Child) {
    let waited = Instant::now();
    while running.try_wait().unwrap().is_none() {
        assert!(waited.elapsed() < Duration::from_secs(60), "it goes on");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn a_tree_is_cleaned_up_after_with_all_it_had_and_goes_whatever_that_leaves_in_it() {
    for (is_pooled, number) in [(false, 260), (true, 261)] {
        let lab = lab(true);
        write(&lab.api, ".git/info/exclude", "config/\n");
        write(&lab.api, "config/local.toml", "key = 1\n");
        settings(&lab, "copy = ['config/local.toml']");
        let slot = is_pooled.then(|| {
            settings(&lab, "worktree = 'pool'");
            prepared_slot(&lab)
        });
        let saw = lab.bin.join("saw");
        let files = "left.txt refund.rs config/local.toml";
        let command = format!("echo left > left.txt; ls {files} > '{}'", saw.display());
        cleans_up(&lab, "stack", &command);

        let ran = lab.yw(&["run", &lab.item(number, "Skip refunds of zero")]);
        assert!(ran.status.success(), "{}", text(&ran.stderr));
        let seen = fs::read_to_string(saw).unwrap();
        assert_eq!(seen, "config/local.toml\nleft.txt\nrefund.rs\n");
        if let Some(slot) = slot {
            assert!(slot.join("refund.rs").exists());
            assert!(!slot.join("left.txt").exists());
            assert_eq!(lab.server.requests_to("/v1/worktrees/release"), 1);
        } else {
            assert!(!tree(&lab, &Lab::key(&ran)).exists());
        }
        assert_eq!(cleanup(&lab), "none_pending");
    }
}

#[test]
fn a_run_that_was_not_prepared_is_cleaned_up_after_and_names_the_command_that_failed() {
    let lab = lab(true);
    let prepares = "[[run.prepare]]\nname = 'install'\ncommand = 'false'\n";
    append(&lab, prepares);
    cleans_up(&lab, "stack", "exit 3");
    let ran = lab.yw(&["run", &lab.item(262, "Skip refunds of zero")]);
    let key = Lab::key(&ran);
    let failed = "the clean-up command 'stack' failed (exit status: 3)";
    let log = log(&lab, &key);
    assert!(log.contains(failed), "{log}");
    assert!(log.contains(": clean-up: stack, failed"), "{log}");
    let said = text(&ran.stderr).to_lowercase();
    assert!(said.contains(failed), "{said}");
    assert_eq!(lab.calls("implement"), 0);
    assert!(!tree(&lab, &key).exists());
    assert_eq!(cleanup(&lab), "none_pending");
}

/// The tree stays after the run at first, since git is told to keep it.
#[test]
fn nothing_cleans_up_after_a_tree_that_holds_what_no_commit_does_until_that_is_gone() {
    let lab = lab(true);
    let locks = "[[run.prepare]]\nname = 'lock'\ncommand = 'git worktree lock .'\n";
    append(&lab, locks);
    let cleaned = lab.bin.join("cleaned");
    cleans_up(&lab, "stack", &format!("echo >> '{}'", cleaned.display()));
    let times = || fs::read_to_string(&cleaned).unwrap().lines().count();
    let ran = lab.yw(&["run", &lab.item(263, "Skip refunds of zero")]);
    let key = Lab::key(&ran);
    let tree = tree(&lab, &key);
    assert_eq!((times(), cleanup(&lab).as_str()), (1, "pending"));

    git(&tree, &["worktree", "unlock", "."]);
    let unsaved = tree.join("unsaved.txt");
    fs::write(&unsaved, "mine\n").unwrap();
    let kept = lab.yw(&["run", "resume", &key]);
    assert!(!text(&kept.stderr).contains("cleans up after its tree"));
    assert_eq!(fs::read_to_string(&unsaved).unwrap(), "mine\n");
    assert_eq!((times(), cleanup(&lab).as_str()), (1, "pending"));

    fs::remove_file(unsaved).unwrap();
    let resumed = lab.yw(&["run", "resume", &key]);
    assert!(resumed.status.success(), "{}", text(&resumed.stderr));
    assert!(!tree.exists());
    assert_eq!((times(), cleanup(&lab).as_str()), (2, "none_pending"));
}

#[test]
fn a_stopped_run_cleans_up_after_itself_until_it_is_stopped_once_more() {
    let lab = lab(true);
    fs::write(lab.bin.join("hang-implement"), "").unwrap();
    let cleans = lab.bin.join("cleans");
    let command = format!("touch '{}'; sleep 600", cleans.display());
    cleans_up(&lab, "stack", &command);
    let (mut running, key) = begun(&lab, &lab.item(264, "Skip refunds of zero"));
    let pid = running.id().to_string();
    for sign in [lab.bin.join("agent"), cleans] {
        wait_until(&mut running, "it is at work", || sign.exists());
        let pressed = Command::new("kill").args(["-INT", &pid]).status();
        assert!(pressed.unwrap().success());
    }
    wait_until_over(&mut running);
    let log = log(&lab, &key);
    let stopped = "the clean-up command 'stack' was stopped";
    assert!(log.contains(stopped), "{log}");
    assert!(!tree(&lab, &key).exists());
    assert_eq!(cleanup(&lab), "none_pending");
}

/// A run in a worktree of the pool that cannot be prepared, and whose clean-up goes on until it is
/// stopped.
struct Pooled {
    lab: Lab,
    slot: PathBuf,
    running: Child,
    key: String,
    /// Is there once its clean-up began.
    cleans: PathBuf,
}

impl Pooled {
    /// The run as it is prepared, which ends once [`Self::ends_unprepared`].
    fn begin(number: u32) -> Self {
        let lab = lab(true);
        let slot = prepared_slot(&lab);
        settings(&lab, "worktree = 'pool'");
        let [prepares, ends, cleans] =
            ["prepares", "ends", "cleans"].map(|sign| lab.bin.join(sign));
        let waits = format!(
            "touch '{}'; while [ ! -e '{}' ]; do sleep 0.05; done; exit 1",
            prepares.display(),
            ends.display()
        );
        let row = format!("[[run.prepare]]\nname = 'install'\ncommand = \"{waits}\"\n");
        append(&lab, &row);
        let command = format!("touch '{}'; sleep 600", cleans.display());
        cleans_up(&lab, "stack", &command);
        let (mut running, key) = begun(&lab, &lab.item(number, "Skip refunds of zero"));
        wait_until(&mut running, "it is prepared", || prepares.exists());
        Self {
            lab,
            slot,
            running,
            key,
            cleans,
        }
    }

    fn ends_unprepared(&self) {
        fs::write(self.lab.bin.join("ends"), "").unwrap();
    }

    /// Ends the hold on the server alone: what this machine keeps of it stays.
    fn loses_its_hold(&self) {
        let files = pool_files(&self.lab, self.slot.parent().unwrap());
        let name = WorktreeName::parse("worktree1").unwrap();
        let hold = files.hold(&name).unwrap();
        let released = self.lab.yw(&["worktree", "release", "worktree1"]);
        assert!(released.status.success(), "{}", text(&released.stderr));
        files.remember_hold(&name, &hold).unwrap();
    }

    /// The log of the run once it is over.
    fn log_at_its_end(&mut self) -> String {
        wait_until_over(&mut self.running);
        log(&self.lab, &self.key)
    }
}

#[test]
fn nothing_cleans_up_in_a_worktree_of_the_pool_that_the_run_holds_no_more() {
    let mut run = Pooled::begin(265);
    run.loses_its_hold();
    run.ends_unprepared();
    let log = run.log_at_its_end();
    let why = "nothing cleaned up: the run may not hold its worktree of the pool any more";
    assert!(log.contains(why), "{log}");
    assert!(!run.cleans.exists());
}

#[test]
fn a_clean_up_ends_with_the_hold_on_the_worktree_and_leaves_what_the_next_holder_has_there() {
    let mut run = Pooled::begin(266);
    let server = &run.lab.server;
    wait_until(&mut run.running, "it is heard", || {
        server.requests_to(BEAT) > 0
    });
    // It asks for its hold every half a minute, and soon again when the server did not hear it.
    server.refuse_once("POST", BEAT);
    run.ends_unprepared();
    wait_until(&mut run.running, "it cleans up", || run.cleans.exists());
    run.loses_its_hold();
    let theirs = run.slot.join("theirs.txt");
    fs::write(&theirs, "unsaved\n").unwrap();
    let log = run.log_at_its_end();
    assert!(theirs.exists(), "{log}");
    let stopped = "the clean-up command 'stack' was stopped";
    assert!(log.contains(stopped), "{log}");
    let why = "the tree stays as it is: the run may not hold its worktree of the pool any more";
    assert!(log.contains(why), "{log}");
}
