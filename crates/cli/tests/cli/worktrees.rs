//! Worktree pools through the command line, in a real git checkout whose committed `.yw.toml`
//! governs it, whose git directory declares a pool, and whose prepare and reset commands are
//! scripts that record what they were given: the
//! first take prepares and the next one resets; the same holder asking again gets its tree back
//! untouched; two takes are two holders; a worktree is a governed checkout that takes from its
//! checkout's pool; the work a reused worktree held is rescued onto a branch; a worktree mid-rebase
//! or whose reset fails is set aside and the next one taken; a worktree somebody still works in is
//! skipped; a take waits for a release; a take under a deadline starts a preparation in the
//! background, one at a time, answers at once when it has nothing to offer, and logs the project's
//! output rather than leaving it on the caller's pipes; a preparation leaves a held worktree alone and
//! follows the settings when they change under it, and so does a take that waits, which goes by what
//! came of the worktree meanwhile as well; a held worktree beyond the pool can be released; a rescue
//! names the untracked files it committed; what a cut-off copying left is cleared before anything is
//! rescued, and a worktree that cannot be cleared of it is set aside; and a checkout without a pool
//! says so.
//!
//! A pool's table in a committed `.yw.toml` runs nothing, and the rest of the file still governs;
//! a pool worktree is marked prepared in its git directory, nothing yw writes lies in its tree,
//! and a base that tracks a `.yw.toml` lends its worktrees like any other.
//!
//! The signs of life left in a worktree keep its holder's hold, and one the server let go of while
//! they could not reach it is taken again for that holder; the upkeep stops the environment of a
//! worktree the server freed once it has been free long enough, and not again until it is taken,
//! leaves a worktree another yw is resetting alone, and names what lies beyond the pool's count;
//! a server without the worktree routes has the signs of life dropped without a word, until it
//! answers them again. A worktree taken for a work item gives the claim on it the branch the
//! worktree is on, sent with its signs of life; one the hooks took for no item learns nothing from
//! a claim another session of the member took, learns the item of the claim its own session
//! renewed once an edit falls under it, and gives that claim its branch; a hold the server let go
//! of is taken again with the item it had learned.
//!
//! Through the tools: a take mints an agent of its own for each call, rescues what the worktree
//! held, and waits for a release; the listing and a release by agent or by name agree with the
//! command line; a release by name lets go only of what the tools' session took; a checkout
//! without a pool and a malformed release are tool errors.
//!
//! Through the hooks: a tool run in a worktree, an edit of a file in one and a command line that
//! runs git in one leave its sign of life; a session working in a worktree another holder has is
//! refused, and one working in a worktree nobody holds takes it again as it is; an agent's end and
//! a session's end let go of what they held.

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Output, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use crate::mcp::Mcp;
use crate::support::{API_REMOTE, Setup, git, json, make_checkout, status, text, write};

/// A checkout `widgets` lending a pool of `count` worktrees, the scripts its commands run, and the
/// log those scripts write.
pub(crate) struct Pool {
    pub(crate) setup: Setup,
    pub(crate) checkout: PathBuf,
    kit: PathBuf,
    log: PathBuf,
}

const PREPARE: &str = r#"#!/bin/sh
echo "prepare $YW_WORKTREE_NAME|$YW_WORKTREE_PATH|$YW_WORKTREE_BASE|$YW_CHECKOUT|$(pwd -P)|$DIBS_WORKTREE_NAME|$DIBS_WORKTREE_PATH|$DIBS_WORKTREE_BASE|$DIBS_CHECKOUT" >> "$KIT/log"
if [ -e "$KIT/slow-prepare" ]; then sleep 3; fi
if [ -e "$KIT/fail-prepare-$YW_WORKTREE_NAME" ]; then exit 5; fi
if [ ! -e "$YW_WORKTREE_PATH/.git" ]; then
  git -C "$YW_CHECKOUT" worktree add -q --detach "$YW_WORKTREE_PATH" "$YW_WORKTREE_BASE" || exit 6
fi
echo "prepared $YW_WORKTREE_NAME"
"#;

const RESET: &str = r#"#!/bin/sh
echo "reset $YW_WORKTREE_NAME|$YW_WORKTREE_PATH|$YW_WORKTREE_BASE|$YW_CHECKOUT|$(pwd -P)" >> "$KIT/log"
echo "resetting $YW_WORKTREE_NAME"
if [ -e "$KIT/background-reset" ]; then sleep 30 & fi
if [ -e "$KIT/slow-reset" ]; then sleep 3; fi
if [ -e "$KIT/fail-reset-$YW_WORKTREE_NAME" ]; then exit 7; fi
cd "$YW_WORKTREE_PATH" && git checkout -q --detach "$YW_WORKTREE_BASE" && git clean -ffdq
"#;

/// The lock `file`, had by somebody else.
fn locked(file: &Path) -> fs::File {
    let mut lock = fs::OpenOptions::new();
    let lock = lock.create(true).truncate(false).write(true);
    let lock = lock.open(file).unwrap();
    lock.lock().unwrap();
    lock
}

const IDLE: &str = r#"#!/bin/sh
echo "idle $YW_WORKTREE_NAME|$YW_WORKTREE_PATH|$YW_WORKTREE_BASE|$YW_CHECKOUT|$(pwd -P)" >> "$KIT/log"
"#;

/// How long a worktree of the test pools stays free before its environment is stopped.
const IDLE_AFTER: Duration = Duration::from_secs(1);

impl Pool {
    pub(crate) fn new(count: u8) -> Self {
        let setup = Setup::new();
        let server = setup.server.url();
        Self::on(setup, &server, count)
    }

    /// A pool whose checkout names the server at `server`, alice signed in to it. The checkout
    /// commits its `.yw.toml`; the pool is declared in its git directory.
    fn on(setup: Setup, server: &str, count: u8) -> Self {
        let checkout = setup.root.path().join("widgets");
        make_checkout(&checkout, server, "acme", Some("api"), API_REMOTE);
        if server != setup.server.url() {
            let out = setup
                .yw(&setup.alice, &setup.elsewhere())
                .args(["login", "--server", server])
                .write_stdin(format!("{}\n", setup.alice.token))
                .output()
                .unwrap();
            assert!(out.status.success(), "{}", text(&out.stderr));
        }
        let kit = setup.root.path().join("kit");
        for (name, script) in [
            ("prepare.sh", PREPARE),
            ("reset.sh", RESET),
            ("idle.sh", IDLE),
        ] {
            let body = script.replacen(
                "#!/bin/sh\n",
                &format!("#!/bin/sh\nKIT='{}'\n", kit.display()),
                1,
            );
            write(&kit, name, &body);
        }
        let table = pool_table(&kit, count);
        write(&checkout.join(".git/yw"), "worktrees.toml", &table);
        let log = kit.join("log");
        Self {
            setup,
            checkout,
            kit,
            log,
        }
    }

    /// The file of the pool's settings, in the checkout's git directory.
    fn settings_file(&self) -> PathBuf {
        self.checkout.join(".git/yw/worktrees.toml")
    }

    /// The mark yw keeps of the worktree `name` in its git directory.
    fn marker(&self, name: &str) -> PathBuf {
        self.checkout
            .join(".git/worktrees")
            .join(name)
            .join("yw/pool-worktree.toml")
    }

    /// The directory of a worktree, as the file system resolves it.
    fn worktree(&self, name: &str) -> PathBuf {
        canonical(&self.setup.root.path().join("widgets-worktrees").join(name))
    }

    /// `yw` as alice, in `cwd`.
    pub(crate) fn yw_in(&self, cwd: &Path, args: &[&str]) -> Output {
        self.setup
            .yw(&self.setup.alice, cwd)
            .args(args)
            .output()
            .unwrap()
    }

    /// `yw` as alice, in the checkout.
    pub(crate) fn yw(&self, args: &[&str]) -> Output {
        self.yw_in(&self.checkout, args)
    }

    /// A take by `agent` that must succeed; answers the path it printed as its last line.
    pub(crate) fn take(&self, agent: &str) -> PathBuf {
        let out = self.yw(&["worktree", "take", "--agent", agent]);
        assert_eq!(status(&out), 0);
        last_line(&out)
    }

    /// A take by `agent` with `more` arguments, begun and not waited for.
    fn taking(&self, agent: &str, more: &[&str]) -> Child {
        self.setup
            .process_as(&self.setup.alice.handle, &self.checkout)
            .args(["worktree", "take", "--agent", agent])
            .args(more)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    }

    /// A take by `agent` that waits for its turn, which somebody else has.
    fn taking_in_turn(&self, agent: &str) -> Child {
        let before = self.asked("/v1/sessions");
        let waiting = self.taking(agent, &[]);
        self.wait_for(|| self.asked("/v1/sessions") > before, "the session");
        std::thread::sleep(Duration::from_millis(500));
        waiting
    }

    pub(crate) fn release(&self, name: &str) {
        let out = self.yw(&["worktree", "release", name]);
        assert_eq!(status(&out), 0);
    }

    /// The steps the scripts ran, as `<step> <worktree>`.
    fn steps(&self) -> Vec<String> {
        fs::read_to_string(&self.log)
            .unwrap_or_default()
            .lines()
            .map(|line| line.split('|').next().unwrap_or_default().to_owned())
            .collect()
    }

    /// The rescue branches of the checkout.
    fn rescues(&self) -> Vec<String> {
        git(
            &self.checkout,
            &[
                "for-each-ref",
                "--format=%(refname:short)",
                "refs/heads/yw/rescue/",
            ],
        )
        .lines()
        .map(str::to_owned)
        .collect()
    }

    /// The one rescue branch that is not among `before`.
    fn new_rescue(&self, before: &[String]) -> String {
        let made: Vec<String> = self
            .rescues()
            .into_iter()
            .filter(|branch| !before.contains(branch))
            .collect();
        assert_eq!(made.len(), 1, "one rescue branch made: {made:?}");
        made[0].clone()
    }

    /// This machine's file of `what` for the worktree `name` (`worktree1.beat`).
    fn state_file(&self, name: &str, what: &str) -> PathBuf {
        let base = self.setup.home(&self.setup.alice).join("state/worktrees");
        let file = format!("{name}.{what}");
        for scope in fs::read_dir(&base).unwrap() {
            for pool in fs::read_dir(scope.unwrap().path()).unwrap() {
                let dir = pool.unwrap().path();
                if dir.join(format!("{name}.free-since")).exists()
                    || dir.join(format!("{name}.hold.json")).exists()
                {
                    return dir.join(file);
                }
            }
        }
        panic!("no state of {name} under {}", base.display());
    }

    /// The pool's settings with its worktrees in `../elsewhere`, made ready by a command that notes
    /// itself as `another`.
    fn moved(&self) -> String {
        let another = PREPARE
            .replace("echo \"prepare ", "echo \"another ")
            .replacen(
                "#!/bin/sh\n",
                &format!("#!/bin/sh\nKIT='{}'\n", self.kit.display()),
                1,
            );
        write(&self.kit, "another.sh", &another);
        let table = fs::read_to_string(self.settings_file()).unwrap();
        table.replace("prepare.sh", "another.sh") + "root = \"../elsewhere\"\n"
    }

    /// `yw worktree prepare worktree1`, for which the pool's settings become `table` while it waits
    /// for a worktree that somebody else has.
    fn prepare_and_wait(&self, table: &str) -> Output {
        let lock = self.lock("worktree1");
        let mut preparing = self
            .setup
            .process_as(&self.setup.alice.handle, &self.checkout)
            .args(["worktree", "prepare", "worktree1"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut said = BufReader::new(preparing.stderr.take().unwrap());
        let mut stderr = String::new();
        while !stderr.contains("waiting for it") {
            assert_ne!(said.read_line(&mut stderr).unwrap(), 0, "{stderr}");
        }
        fs::write(self.settings_file(), table).unwrap();
        drop(lock);
        said.read_to_string(&mut stderr).unwrap();
        Output {
            status: preparing.wait().unwrap(),
            stdout: Vec::new(),
            stderr: stderr.into_bytes(),
        }
    }

    /// A take of the only worktree by `agent-2`, which asks every second for 20 seconds. Once it asked, the
    /// pool's settings become `table`, and `then` is done.
    fn take_and_wait(&self, table: &str, then: impl FnOnce()) -> Output {
        let before = self.asked("/v1/worktrees/take");
        let waiting = self
            .setup
            .process_as(&self.setup.alice.handle, &self.checkout)
            .args(["worktree", "take", "--agent", "agent-2"])
            .args(["--wait", "20s", "--poll-every", "1s"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        self.wait_for(|| self.asked("/v1/worktrees/take") > before, "a take");
        fs::write(self.settings_file(), table).unwrap();
        then();
        waiting.wait_with_output().unwrap()
    }

    /// How often the server was asked for `path`.
    fn asked(&self, path: &str) -> usize {
        let log = self.setup.server.request_log();
        log.iter().filter(|line| line.contains(path)).count()
    }

    /// Has `yw worktree prepare worktree1` be at the project's command, for some seconds, by the time the
    /// next take hears from the server.
    fn prepare_during_the_next_take(&self) {
        write(&self.kit, "slow-prepare", "");
        let handle = &self.setup.alice.handle;
        let mut prepare = self.setup.process_as(handle, &self.checkout);
        prepare.args(["worktree", "prepare", "worktree1"]);
        prepare.stdin(Stdio::null()).stdout(Stdio::null());
        prepare.stderr(Stdio::null());
        let log = self.log.clone();
        let steps = move || fs::read_to_string(&log).unwrap_or_default().lines().count();
        let before = steps();
        let begins = move || {
            std::thread::spawn(move || prepare.status());
            let started = Instant::now();
            while steps() == before && started.elapsed() < Duration::from_secs(20) {
                std::thread::sleep(Duration::from_millis(20));
            }
        };
        let server = &self.setup.server;
        server.meanwhile("POST", "/v1/worktrees/take", begins);
    }

    /// The lock of the worktree `name`, had by somebody else.
    fn lock(&self, name: &str) -> fs::File {
        locked(&self.lock_file(name))
    }

    pub(crate) fn listed(&self) -> serde_json::Value {
        let out = self.yw(&["worktree", "list", "--json"]);
        assert_eq!(status(&out), 0);
        json(&out)
    }

    /// `yw worktree upkeep --json`, which must succeed; answers what it printed.
    pub(crate) fn upkeep(&self) -> serde_json::Value {
        let out = self.yw(&["worktree", "upkeep", "--json"]);
        assert_eq!(status(&out), 0);
        json(&out)
    }

    /// Leaves a sign of life in a worktree through the command line.
    pub(crate) fn beat(&self, name: &str) {
        let out = self.yw(&["worktree", "beat", name]);
        assert_eq!(status(&out), 0);
    }

    /// `yw hook neutral <event>` in `cwd`, for the hook session `sess-1234-abcd`, with the
    /// event's own `fields`.
    pub(crate) fn hook(&self, cwd: &Path, event: &str, fields: serde_json::Value) -> Output {
        let mut input = serde_json::json!({
            "protocol": 1,
            "session": "sess-1234-abcd",
            "cwd": cwd.to_string_lossy(),
        });
        for (key, value) in fields.as_object().unwrap() {
            input[key] = value.clone();
        }
        self.setup
            .yw(&self.setup.alice, cwd)
            .args(["hook", "neutral", event])
            .write_stdin(input.to_string())
            .output()
            .unwrap()
    }

    /// The decision of a hook's reply, which exits 0.
    pub(crate) fn decided(out: &Output) -> serde_json::Value {
        assert_eq!(status(out), 0, "{}", text(&out.stderr));
        json(out)
    }

    /// A take by `agent` under `deadline`, as JSON; answers the output and how long it took.
    fn take_within(&self, agent: &str, deadline: &str) -> (Output, Duration) {
        let started = Instant::now();
        let out = self.yw(&[
            "worktree",
            "take",
            "--agent",
            agent,
            "--deadline",
            deadline,
            "--poll-every",
            "1s",
            "--json",
        ]);
        (out, started.elapsed())
    }

    /// Waits up to 20 seconds for `done`, failing the test with `what` otherwise.
    fn wait_for(&self, done: impl Fn() -> bool, what: &str) {
        let started = Instant::now();
        while !done() {
            assert!(
                started.elapsed() < Duration::from_secs(20),
                "{what} never came: {:?}",
                self.steps()
            );
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// Makes the branch `branch` from `main` with what `files` writes in its tree, committed, and
    /// leaves the checkout as it was.
    fn branch_with(&self, branch: &str, files: impl FnOnce(&Path)) {
        let tree = self.setup.root.path().join(format!("{branch}-tree"));
        let tree_arg = tree.to_str().unwrap();
        git(
            &self.checkout,
            &["worktree", "add", "-q", "-b", branch, tree_arg, "main"],
        );
        files(&tree);
        git(&tree, &["add", "-f", "-A"]);
        git(&tree, &["commit", "-q", "-m", "a base of its own"]);
        git(&self.checkout, &["worktree", "remove", "--force", tree_arg]);
    }

    /// Makes `base` what the pool's worktrees are reset to.
    fn set_base(&self, base: &str) {
        let file = self.settings_file();
        let config = fs::read_to_string(&file).unwrap();
        assert!(config.contains("base = \"main\""));
        fs::write(
            &file,
            config.replace("base = \"main\"", &format!("base = \"{base}\"")),
        )
        .unwrap();
    }

    /// How often the idle command ran for `name`.
    fn idles(&self, name: &str) -> usize {
        let step = format!("idle {name}");
        self.steps().iter().filter(|line| **line == step).count()
    }

    /// Waits until the worktrees freed now have been free long enough to be stopped.
    fn wait_out_idle_after(&self) {
        std::thread::sleep(IDLE_AFTER + Duration::from_millis(200));
    }
}

/// The `.yw.toml` of the checkout at `root` names `project` from now on.
fn names_project(root: &Path, project: &str) {
    let file = root.join(".yw.toml");
    let named = fs::read_to_string(&file).unwrap();
    let named = named.lines().map(|line| match line.starts_with("project") {
        true => format!("project = \"{project}\"\n"),
        false => format!("{line}\n"),
    });
    fs::write(&file, named.collect::<String>()).unwrap();
}

/// The `[worktrees]` table of a pool of `count` worktrees whose commands are the scripts in `kit`.
fn pool_table(kit: &Path, count: u8) -> String {
    format!(
        "[worktrees]\ncount = {count}\nbase = \"main\"\nprepare = \"sh '{}'\"\nreset = \"sh '{}'\"\nidle = \"sh '{}'\"\nidle_after = \"{}s\"\n",
        in_toml_string(&kit.join("prepare.sh")),
        in_toml_string(&kit.join("reset.sh")),
        in_toml_string(&kit.join("idle.sh")),
        IDLE_AFTER.as_secs()
    )
}

/// A path as it stands inside a TOML basic string: a Windows path's backslashes escaped.
fn in_toml_string(path: &Path) -> String {
    path.display()
        .to_string()
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
}

fn canonical(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn last_line(out: &Output) -> PathBuf {
    let stdout = text(&out.stdout);
    let line = stdout.lines().last().unwrap_or_default().to_owned();
    canonical(Path::new(&line))
}

#[test]
fn a_take_prepares_a_new_worktree_and_resets_it_when_it_is_taken_again() {
    let pool = Pool::new(3);
    let out = pool.yw(&["worktree", "take", "--purpose", "fix the totals"]);
    assert_eq!(status(&out), 0);
    assert_eq!(last_line(&out), pool.worktree("worktree1"));
    assert_eq!(pool.steps(), ["prepare worktree1"]);
    let line = fs::read_to_string(&pool.log).unwrap();
    let fields: Vec<&str> = line.trim().split('|').collect();
    assert_eq!(canonical(Path::new(fields[1])), pool.worktree("worktree1"));
    assert_eq!(fields[2], "main");
    assert_eq!(canonical(Path::new(fields[3])), canonical(&pool.checkout));
    assert_eq!(
        canonical(Path::new(fields[4])),
        canonical(&pool.checkout),
        "a command runs in the checkout"
    );
    assert_eq!(
        [fields[5], fields[6], fields[7], fields[8]],
        [
            fields[0].trim_start_matches("prepare "),
            fields[1],
            fields[2],
            fields[3]
        ],
        "each variable is set under its older name too, to the same value"
    );
    let said = text(&out.stderr);
    assert!(said.contains("prepared worktree1"), "{said}");
    assert!(
        !text(&out.stdout).contains("prepared worktree1"),
        "a command's output stays off the path's stream"
    );
    assert!(
        said.contains("--agent cli-"),
        "the minted key is told: {said}"
    );

    let mark = fs::read_to_string(pool.marker("worktree1")).unwrap();
    assert!(mark.contains("[pool_worktree]"), "{mark}");
    assert!(mark.contains("name = \"worktree1\""), "{mark}");

    pool.release("worktree1");
    let again = pool.yw(&["worktree", "take", "--json"]);
    assert_eq!(status(&again), 0);
    let answer = json(&again);
    assert_eq!(answer["worktree"], "worktree1");
    assert_eq!(answer["prepared"], false);
    assert_eq!(answer["again"], false);
    assert_eq!(pool.steps(), ["prepare worktree1", "reset worktree1"]);
}

#[test]
fn the_same_holder_asking_again_gets_its_worktree_untouched() {
    let pool = Pool::new(2);
    let path = pool.take("agent-7");
    write(&path, "half-done.txt", "work in progress\n");
    let out = pool.yw(&["worktree", "take", "--agent", "agent-7"]);
    assert_eq!(status(&out), 0);
    assert_eq!(last_line(&out), path);
    assert!(
        text(&out.stderr).contains("left as it is"),
        "{}",
        text(&out.stderr)
    );
    assert_eq!(
        pool.steps(),
        ["prepare worktree1"],
        "neither reset nor prepared"
    );
    assert!(pool.rescues().is_empty(), "nothing rescued");
    assert!(path.join("half-done.txt").exists());
}

#[test]
fn two_takes_without_an_agent_are_two_holders_with_two_worktrees() {
    let pool = Pool::new(3);
    let first = pool.yw(&["worktree", "take", "--json"]);
    let second = pool.yw(&["worktree", "take", "--json"]);
    assert_eq!((status(&first), status(&second)), (0, 0));
    let (first, second) = (json(&first), json(&second));
    assert_eq!(first["worktree"], "worktree1");
    assert_eq!(second["worktree"], "worktree2");
    assert_ne!(first["agent"], second["agent"]);
    assert_eq!(first["session_id"], second["session_id"]);
}

#[test]
fn a_worktree_is_a_governed_checkout_that_takes_from_its_checkouts_pool() {
    let pool = Pool::new(3);
    let first = pool.take("agent-1");
    let out = pool.yw_in(&first, &["worktree", "take", "--agent", "agent-2"]);
    assert_eq!(status(&out), 0);
    let second = last_line(&out);
    assert_eq!(second, pool.worktree("worktree2"));
    let status_inside = pool.yw_in(&second, &["status"]);
    assert_eq!(
        status(&status_inside),
        0,
        "the worktree's .yw.toml signs in"
    );
    let released = pool.yw_in(&second, &["worktree", "release"]);
    assert_eq!(status(&released), 0);
    assert!(text(&released.stdout).contains("Released worktree2."));
    let listed = pool.listed();
    assert_eq!(listed["worktrees"][1]["held"], serde_json::Value::Null);
    assert_eq!(listed["worktrees"][0]["held"]["agent"], "agent-1");
}

#[test]
fn a_worktree_whose_yw_toml_names_another_project_is_still_of_its_checkouts_pool() {
    let pool = Pool::new(2);
    let worktree = pool.take("agent-1");
    names_project(&worktree, "globex");
    let inside = |args: &[&str]| {
        let out = pool.yw_in(&worktree, &[&["worktree"], args].concat());
        assert_eq!(status(&out), 0, "{args:?}: {}", text(&out.stderr));
        out
    };
    for args in [
        &["beat", "worktree1"][..],
        &["upkeep"],
        &["prepare", "worktree2"],
        &["take", "--agent", "agent-2"],
    ] {
        inside(args);
    }
    let sent = || {
        let asked = pool.setup.server.request_log();
        asked
            .iter()
            .filter(|call| call.contains("/v1/worktrees/beat"))
            .count()
    };
    let before = sent();
    pool.beat("worktree1");
    let synced = pool.yw_in(&worktree, &["sync", "--force"]);
    assert_eq!(status(&synced), 0, "{}", text(&synced.stderr));
    assert_eq!(sent(), before + 1, "a sync there sends the sign of life");
    let doctor = pool.yw_in(&worktree, &["doctor"]);
    let told = text(&doctor.stderr);
    let passed_over = format!("{} is ignored", worktree.join(".yw.toml").display());
    assert_eq!(told.matches(&passed_over).count(), 1, "said once: {told}");
    let listed = json(&inside(&["list", "--json"]));
    assert_eq!(listed["worktrees"][0]["held"]["agent"], "agent-1");
    assert_eq!(listed["worktrees"][1]["held"]["agent"], "agent-2");
    inside(&["release"]);
    let listed = pool.listed();
    assert_eq!(listed["worktrees"][0]["held"], serde_json::Value::Null);
    assert_eq!(listed["worktrees"][1]["held"]["agent"], "agent-2");
}

#[test]
fn the_work_a_reused_worktree_held_is_rescued_and_a_clean_one_is_not() {
    let pool = Pool::new(1);
    let path = pool.take("agent-1");
    pool.release("worktree1");

    write(&path, "notes.txt", "keep me\n");
    let out = pool.yw(&["worktree", "take", "--agent", "agent-2"]);
    assert_eq!(status(&out), 0);
    let rescues = pool.rescues();
    assert_eq!(rescues.len(), 1, "{rescues:?}");
    let dirty = rescues[0].clone();
    assert!(dirty.starts_with("yw/rescue/worktree1-"), "{dirty}");
    assert!(text(&out.stderr).contains(&dirty), "{}", text(&out.stderr));
    assert_eq!(
        git(&pool.checkout, &["show", &format!("{dirty}:notes.txt")]),
        "keep me\n"
    );
    assert_eq!(
        git(&pool.checkout, &["log", "-1", "--format=%an|%s", &dirty]).trim(),
        "alice|yw: rescued from worktree1 before reuse"
    );
    assert!(
        !path.join("notes.txt").exists(),
        "the reset cleaned the tree"
    );

    pool.release("worktree1");
    pool.take("agent-3");
    assert_eq!(pool.rescues().len(), 1, "a clean worktree is not rescued");

    write(&path, "detached.txt", "a commit on no branch\n");
    git(&path, &["add", "detached.txt"]);
    git(&path, &["commit", "-q", "-m", "detached work"]);
    let detached_commit = git(&path, &["rev-parse", "HEAD"]);
    pool.release("worktree1");
    let before = pool.rescues();
    pool.take("agent-4");
    let detached = pool.new_rescue(&before);
    assert_eq!(
        git(&pool.checkout, &["rev-parse", &detached]),
        detached_commit,
        "the detached commit is kept on a rescue branch"
    );

    git(&path, &["switch", "-q", "-c", "feature"]);
    write(&path, "feature.txt", "committed\n");
    git(&path, &["add", "feature.txt"]);
    git(&path, &["commit", "-q", "-m", "feature work"]);
    let feature = git(&path, &["rev-parse", "HEAD"]);
    write(&path, "feature.txt", "changed after the commit\n");
    pool.release("worktree1");
    let before = pool.rescues();
    pool.take("agent-5");
    assert_eq!(
        git(&pool.checkout, &["rev-parse", "feature"]),
        feature,
        "the branch the worktree was on is not moved"
    );
    let on_branch = pool.new_rescue(&before);
    assert_eq!(
        git(
            &pool.checkout,
            &["show", &format!("{on_branch}:feature.txt")]
        ),
        "changed after the commit\n",
        "the uncommitted change is kept"
    );
    let older = "dibs/rescue/worktree1-20250101T000000";
    git(&pool.checkout, &["branch", older, "main"]);
    let listed = pool.listed();
    let listed_rescues = listed["worktrees"][0]["rescue_branches"]
        .as_array()
        .unwrap();
    assert_eq!(listed_rescues.len(), 4, "{listed_rescues:?}");
    assert!(
        listed_rescues.contains(&serde_json::json!(older)),
        "a rescue branch under the older prefix is listed: {listed_rescues:?}"
    );
    let said = text(&pool.yw(&["worktree", "list"]).stdout);
    assert!(said.contains(older), "{said}");
}

#[test]
fn a_worktree_mid_rebase_is_set_aside_and_the_next_one_is_taken() {
    let pool = Pool::new(2);
    let first = pool.take("agent-1");
    pool.release("worktree1");
    let git_dir = git(&first, &["rev-parse", "--absolute-git-dir"]);
    fs::create_dir_all(Path::new(git_dir.trim()).join("rebase-merge")).unwrap();
    write(&first, ".yw-copying", "TOKEN=x\n");

    let out = pool.yw(&["worktree", "take", "--agent", "agent-2"]);
    assert_eq!(status(&out), 0);
    assert_eq!(last_line(&out), pool.worktree("worktree2"));
    let said = text(&out.stderr);
    assert!(said.contains("a rebase is in progress"), "{said}");
    assert!(said.contains("yw worktree prepare worktree1"), "{said}");
    assert!(pool.rescues().is_empty());
    #[cfg(unix)]
    assert!(
        !first.join(".yw-copying").exists(),
        "whoever finishes the rebase finds no part of a copied file to commit"
    );
    let listed = pool.listed();
    assert!(
        listed["worktrees"][0]["broken"]["reason"]
            .as_str()
            .unwrap()
            .contains("rebase"),
        "{listed}"
    );
    assert_eq!(
        listed["worktrees"][0]["held"],
        serde_json::Value::Null,
        "its hold was released"
    );

    let busy = pool.yw(&["worktree", "take", "--agent", "agent-3"]);
    assert_eq!(status(&busy), 1, "the broken one is not handed out");
    assert!(text(&busy.stderr).contains("Set aside as broken: worktree1"));

    let prepared = pool.yw(&["worktree", "prepare", "worktree1"]);
    assert_eq!(status(&prepared), 0);
    assert_eq!(
        pool.listed()["worktrees"][0]["broken"],
        serde_json::Value::Null
    );
}

#[test]
fn a_failing_reset_sets_the_worktree_aside_and_the_next_one_is_taken() {
    let pool = Pool::new(2);
    pool.take("agent-1");
    pool.release("worktree1");
    write(&pool.kit, "fail-reset-worktree1", "");
    let out = pool.yw(&["worktree", "take", "--agent", "agent-2"]);
    assert_eq!(status(&out), 0);
    assert_eq!(last_line(&out), pool.worktree("worktree2"));
    assert_eq!(
        pool.steps(),
        ["prepare worktree1", "reset worktree1", "prepare worktree2"]
    );
    let listed = pool.listed();
    let reason = listed["worktrees"][0]["broken"]["reason"].as_str().unwrap();
    assert!(
        reason.contains("reset command failed with status 7"),
        "{reason}"
    );

    fs::remove_file(pool.kit.join("fail-reset-worktree1")).unwrap();
    write(&pool.kit, "fail-prepare-worktree1", "");
    let failed = pool.yw(&["worktree", "prepare", "worktree1"]);
    assert_eq!(status(&failed), 1);
    assert!(
        text(&failed.stderr).contains("prepare command failed with status 5"),
        "{}",
        text(&failed.stderr)
    );
}

#[test]
fn every_worktree_failing_ends_the_take_with_why() {
    let pool = Pool::new(2);
    write(&pool.kit, "fail-prepare-worktree1", "");
    write(&pool.kit, "fail-prepare-worktree2", "");
    let out = pool.yw(&["worktree", "take", "--agent", "agent-1"]);
    assert_eq!(status(&out), 1);
    let said = text(&out.stderr);
    assert!(
        said.contains("No worktree of this pool could be made ready"),
        "{said}"
    );
    assert!(
        said.contains("worktree2: its prepare command failed"),
        "{said}"
    );
    let listed = pool.listed();
    for worktree in listed["worktrees"].as_array().unwrap() {
        assert_eq!(worktree["held"], serde_json::Value::Null, "{worktree}");
    }
}

#[test]
fn a_worktree_with_a_sign_of_life_after_its_release_is_skipped() {
    let pool = Pool::new(2);
    pool.take("agent-1");
    pool.release("worktree1");
    assert_eq!(
        pool.listed()["worktrees"][0]["in_use_until"],
        serde_json::Value::Null
    );
    let beat = pool.state_file("worktree1", "beat");
    fs::write(&beat, b"").unwrap();
    // A file's change time comes from a coarser clock than the one the release is dated by, so a
    // beat written at once may read as older than the release; it is dated a second later instead.
    fs::File::options()
        .write(true)
        .open(&beat)
        .unwrap()
        .set_modified(std::time::SystemTime::now() + Duration::from_secs(1))
        .unwrap();
    assert!(pool.listed()["worktrees"][0]["in_use_until"].is_string());
    let said = text(&pool.yw(&["worktree", "list"]).stdout);
    assert!(
        said.contains("worktree1  prepared; held by nobody, but somebody was at work in it"),
        "{said}"
    );
    let out = pool.yw(&["worktree", "take", "--agent", "agent-2"]);
    assert_eq!(status(&out), 0);
    assert_eq!(last_line(&out), pool.worktree("worktree2"));
    assert_eq!(pool.steps(), ["prepare worktree1", "prepare worktree2"]);
}

#[test]
fn a_waiting_take_gets_the_worktree_once_its_holder_releases_it() {
    let pool = Pool::new(1);
    let path = pool.take("agent-1");
    let busy = pool.yw(&["worktree", "take", "--agent", "agent-2"]);
    assert_eq!(status(&busy), 1);
    let said = text(&busy.stderr);
    assert!(said.contains("worktree1 by the agent agent-1"), "{said}");

    let waiting = pool
        .setup
        .process_as("alice", &pool.checkout)
        .args([
            "worktree",
            "take",
            "--agent",
            "agent-2",
            "--wait",
            "20s",
            "--poll-every",
            "1s",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    std::thread::sleep(Duration::from_millis(1500));
    let released = pool.yw(&["worktree", "release", "--agent", "agent-1"]);
    assert_eq!(status(&released), 0);
    let out = waiting.wait_with_output().unwrap();
    assert_eq!(status(&out), 0);
    assert_eq!(last_line(&out), path);
}

#[test]
fn a_take_that_waits_for_a_free_worktree_goes_on_with_the_pool_there_is_by_then() {
    let pool = Pool::new(1);
    pool.take("agent-1");
    let out = pool.take_and_wait(&pool.moved(), || {});
    assert_eq!(status(&out), 0, "{}", text(&out.stderr));
    let elsewhere = pool.setup.root.path().join("elsewhere/worktree1");
    assert_eq!(last_line(&out), canonical(&elsewhere));
    assert_eq!(pool.steps(), ["prepare worktree1", "another worktree1"]);
}

#[test]
fn a_take_that_waited_for_the_worktree_it_got_does_what_the_file_says_by_then() {
    let pool = Pool::new(1);
    let path = pool.take("agent-1");
    pool.release("worktree1");
    let table = fs::read_to_string(pool.settings_file()).unwrap();
    let reset = fs::read_to_string(pool.kit.join("reset.sh")).unwrap();
    let corrected = reset.replace("echo \"reset ", "echo \"corrected ");
    write(&pool.kit, "corrected.sh", &corrected);

    let lock = pool.lock("worktree1");
    let table = table.replace("reset.sh", "corrected.sh");
    let out = pool.take_and_wait(&table, || drop(lock));
    assert_eq!(status(&out), 0, "{}", text(&out.stderr));
    assert_eq!(last_line(&out), path);
    assert_eq!(pool.steps(), ["prepare worktree1", "corrected worktree1"]);
    pool.release("worktree1");

    let renamed = format!("{table}prefix = \"tree\"\n");
    for (by_then, command, name) in [
        (renamed, "prepare", "tree1"),
        (pool.moved(), "another", "worktree1"),
    ] {
        let lock = pool.lock("worktree1");
        let before = pool.steps().len();
        let out = pool.take_and_wait(&by_then, || drop(lock));
        assert_eq!(status(&out), 0, "{}", text(&out.stderr));
        assert_ne!(last_line(&out), path);
        assert_eq!(pool.steps()[before..], [format!("{command} {name}")]);
        pool.release(name);
        fs::write(pool.settings_file(), &table).unwrap();
        assert!(pool.listed()["worktrees"][0]["held"].is_null());
    }
}

#[test]
fn a_take_goes_on_with_the_pool_there_is_once_a_worktree_failed_and_tells_only_of_that_pool() {
    let pool = Pool::new(1);
    pool.take("agent-1");
    pool.release("worktree1");
    write(&pool.kit, "next.toml", &pool.moved());
    let moves = "mv \"$KIT/next.toml\" \"$YW_CHECKOUT/.git/yw/worktrees.toml\"\nexit 7\n";
    let reset = fs::read_to_string(pool.kit.join("reset.sh")).unwrap();
    let reset = reset.replace(
        "cd \"$YW_WORKTREE_PATH\"",
        &format!("{moves}cd \"$YW_WORKTREE_PATH\""),
    );
    write(&pool.kit, "reset.sh", &reset);
    write(&pool.kit, "fail-prepare-worktree1", "");

    let out = pool.yw(&["worktree", "take", "--agent", "agent-2", "--json"]);
    assert_eq!(
        pool.steps(),
        ["prepare worktree1", "reset worktree1", "another worktree1"]
    );
    assert_eq!(
        json(&out)["error"]["message"],
        "No worktree of this pool could be made ready: worktree1: its prepare command failed with status 5."
    );
}

#[test]
fn a_take_that_waited_for_a_preparation_goes_by_what_came_of_it() {
    let pool = Pool::new(1);
    pool.prepare_during_the_next_take();
    let out = pool.yw(&["worktree", "take", "--agent", "agent-1"]);
    assert_eq!(status(&out), 0, "{}", text(&out.stderr));
    assert_eq!(pool.steps(), ["prepare worktree1", "reset worktree1"]);
    pool.release("worktree1");

    write(&pool.kit, "fail-prepare-worktree1", "");
    pool.prepare_during_the_next_take();
    let out = pool.yw(&["worktree", "take", "--agent", "agent-2", "--json"]);
    assert_eq!(
        json(&out)["error"]["message"],
        "No worktree of this pool is free to hand out. Set aside as broken: worktree1; yw worktree prepare <name> takes one back."
    );
    assert!(text(&out.stderr).contains("yw worktree prepare worktree1 takes it back"));
    assert!(pool.listed()["worktrees"][0]["held"].is_null());
}

#[test]
fn a_take_whose_worktree_was_set_aside_meanwhile_sees_what_else_the_pool_has() {
    let pool = Pool::new(2);
    pool.take("agent-1");
    pool.release("worktree1");
    write(&pool.kit, "fail-prepare-worktree1", "");
    pool.prepare_during_the_next_take();
    let args = ["--agent", "agent-2", "--deadline", "60s", "--json"];
    let out = pool.yw(&[&["worktree", "take"], &args[..]].concat());
    assert_eq!(json(&out)["error"]["code"], "worktree_preparing");
    let is_ready = || pool.marker("worktree2").exists();
    pool.wait_for(is_ready, "the other worktree");
}

#[test]
fn a_holder_who_asks_again_while_their_worktree_is_being_reset_gets_it_untouched() {
    let pool = Pool::new(1);
    let path = pool.take("agent-1");
    pool.release("worktree1");
    write(&pool.kit, "slow-reset", "");
    let mut first = pool.taking("agent-1", &[]);
    pool.wait_for(|| pool.steps().len() == 2, "the reset");
    assert_eq!(pool.take("agent-1"), path);
    assert!(first.wait().unwrap().success());
    assert_eq!(pool.steps(), ["prepare worktree1", "reset worktree1"]);
}

#[test]
fn a_holder_whose_first_take_ran_out_of_time_gets_the_worktree_reset_by_the_second() {
    let pool = Pool::new(1);
    pool.take("agent-1");
    pool.release("worktree1");
    write(&pool.kit, "slow-reset", "");
    let mut first = pool.taking("agent-1", &["--deadline", "2s"]);
    pool.wait_for(|| pool.steps().len() == 2, "the reset");
    fs::remove_file(pool.kit.join("slow-reset")).unwrap();
    pool.take("agent-1");
    assert!(!first.wait().unwrap().success());
    let twice = ["prepare worktree1", "reset worktree1", "reset worktree1"];
    assert_eq!(pool.steps(), twice);
    assert_eq!(pool.listed()["worktrees"][0]["held"]["agent"], "agent-1");
}

#[test]
fn a_take_that_ends_while_another_of_its_holder_goes_on_leaves_the_worktree_held() {
    let pool = Pool::new(1);
    pool.take("agent-1");
    pool.release("worktree1");
    write(&pool.kit, "slow-reset", "");
    let mut first = pool.taking("agent-1", &[]);
    pool.wait_for(|| pool.steps().len() == 2, "the reset");
    let (second, _) = pool.take_within("agent-1", "1s");
    assert_eq!(json(&second)["error"]["code"], "worktree_unusable");
    assert!(first.wait().unwrap().success());
    assert_eq!(pool.steps(), ["prepare worktree1", "reset worktree1"]);
    assert_eq!(pool.listed()["worktrees"][0]["held"]["agent"], "agent-1");
}

#[test]
fn a_take_that_waited_its_turn_goes_by_the_pool_there_is_by_then() {
    let pool = Pool::new(1);
    let turn = pool.turn_of("agent-1");
    write(&pool.kit, "fail-prepare-worktree1", "");
    assert_eq!(status(&pool.yw(&["worktree", "prepare", "worktree1"])), 1);
    let turn = locked(&turn);
    let waiting = pool.taking_in_turn("agent-1");
    let table = fs::read_to_string(pool.settings_file()).unwrap();
    let larger = table.replace("count = 1", "count = 2");
    fs::write(pool.settings_file(), larger).unwrap();
    drop(turn);
    let out = waiting.wait_with_output().unwrap();
    assert_eq!(status(&out), 0, "{}", text(&out.stderr));
    assert_eq!(last_line(&out), pool.worktree("worktree2"));
}

#[test]
fn a_take_whose_pool_moved_while_it_waited_its_turn_waits_for_its_turn_there() {
    let pool = Pool::new(1);
    let table = fs::read_to_string(pool.settings_file()).unwrap();
    let here = pool.turn_of("agent-1");
    let moved = pool.moved();
    fs::write(pool.settings_file(), &moved).unwrap();
    let there = pool.turn_of("agent-1");
    assert_ne!(here, there);
    fs::write(pool.settings_file(), &table).unwrap();
    let (here, there) = (locked(&here), locked(&there));
    let mut waiting = pool.taking_in_turn("agent-1");
    fs::write(pool.settings_file(), &moved).unwrap();
    for turn in [here, there] {
        std::thread::sleep(Duration::from_millis(500));
        assert!(waiting.try_wait().unwrap().is_none());
        drop(turn);
    }
    let out = waiting.wait_with_output().unwrap();
    assert_eq!(status(&out), 0, "{}", text(&out.stderr));
    let elsewhere = pool.setup.root.path().join("elsewhere/worktree1");
    assert_eq!(last_line(&out), canonical(&elsewhere));
}

#[test]
fn a_take_that_waits_for_a_free_worktree_does_not_hold_up_another_of_its_holder() {
    let pool = Pool::new(1);
    pool.take("agent-1");
    let before = pool.asked("/v1/worktrees/take");
    let mut waiting = pool.taking("agent-2", &["--wait", "20s", "--poll-every", "10s"]);
    let has_asked = || pool.asked("/v1/worktrees/take") > before;
    pool.wait_for(has_asked, "a take");
    let (other, _) = pool.take_within("agent-2", "3s");
    assert_eq!(json(&other)["error"]["code"], "worktree_busy");
    waiting.kill().unwrap();
    waiting.wait().unwrap();
}

#[test]
fn a_take_that_was_killed_while_it_waited_for_the_worktree_is_finished_by_the_next_one() {
    let pool = Pool::new(1);
    pool.take("agent-1");
    pool.release("worktree1");
    let lock = pool.lock("worktree1");
    let mut killed = pool.taking("agent-2", &[]);
    let record = pool.state_file("worktree1", "hold.json");
    pool.wait_for(|| record.exists(), "the record of the holder");
    killed.kill().unwrap();
    killed.wait().unwrap();
    drop(lock);
    pool.take("agent-2");
    assert_eq!(pool.steps(), ["prepare worktree1", "reset worktree1"]);
}

#[test]
fn a_take_whose_worktree_was_released_meanwhile_ends_with_one_it_holds() {
    let pool = Pool::new(1);
    pool.take("agent-1");
    pool.release("worktree1");
    let lock = pool.lock("worktree1");
    let mut waiting = pool.taking("agent-2", &[]);
    let record = pool.state_file("worktree1", "hold.json");
    pool.wait_for(|| record.exists(), "the record of the holder");
    pool.release("worktree1");
    drop(lock);
    assert!(waiting.wait().unwrap().success());
    assert_eq!(pool.listed()["worktrees"][0]["held"]["agent"], "agent-2");

    pool.release("worktree1");
    write(&pool.kit, "slow-reset", "");
    let mut resetting = pool.taking("agent-2", &[]);
    pool.wait_for(|| pool.steps().len() == 3, "the reset");
    pool.release("worktree1");
    assert!(resetting.wait().unwrap().success());
    assert_eq!(pool.listed()["worktrees"][0]["held"]["agent"], "agent-2");
}

#[test]
fn a_worktree_that_could_not_be_released_is_reset_by_the_next_take_of_its_holder() {
    let pool = Pool::new(1);
    pool.take("agent-1");
    pool.release("worktree1");
    write(&pool.kit, "slow-reset", "");
    pool.setup
        .server
        .refuse_once("POST", "/v1/worktrees/release");
    let (cut_short, _) = pool.take_within("agent-1", "2s");
    assert_eq!(json(&cut_short)["error"]["code"], "worktree_unusable");
    fs::remove_file(pool.kit.join("slow-reset")).unwrap();
    pool.take("agent-1");
    let twice = ["prepare worktree1", "reset worktree1", "reset worktree1"];
    assert_eq!(pool.steps(), twice);
}

#[test]
fn a_holder_whom_this_machine_forgot_gets_their_worktree_untouched_while_the_pool_has_it() {
    let pool = Pool::new(2);
    pool.take("agent-1");
    let path = pool.take("agent-2");
    pool.release("worktree1");
    let steps = pool.steps();
    let record = pool.state_file("worktree2", "hold.json");
    fs::remove_file(&record).unwrap();
    assert_eq!(pool.take("agent-2"), path);
    assert_eq!(pool.steps(), steps);

    fs::remove_file(&record).unwrap();
    let lock = pool.lock("worktree2");
    let table = fs::read_to_string(pool.settings_file()).unwrap();
    let smaller = table.replace("count = 2", "count = 1");
    assert_ne!(smaller, table);
    let out = pool.take_and_wait(&smaller, || drop(lock));
    assert_eq!(status(&out), 0, "{}", text(&out.stderr));
    assert_eq!(last_line(&out), pool.worktree("worktree1"));
}

#[test]
fn a_worktree_set_aside_is_not_handed_back_to_a_holder_whom_this_machine_forgot() {
    let pool = Pool::new(2);
    pool.take("agent-1");
    fs::remove_file(pool.state_file("worktree1", "hold.json")).unwrap();
    write(&pool.kit, "fail-prepare-worktree1", "");
    let prepared = pool.yw(&["worktree", "prepare", "worktree1"]);
    assert_eq!(status(&prepared), 1, "{}", text(&prepared.stderr));

    let server = &pool.setup.server;
    server.refuse_once("POST", "/v1/worktrees/release");
    let out = pool.yw(&["worktree", "take", "--agent", "agent-1", "--json"]);
    assert_eq!(
        json(&out)["error"]["message"],
        "worktree1 could not be used, and the server still holds it for the one who asked. Run yw worktree release worktree1, then try again."
    );
    let why = "it is set aside (its prepare command failed with status 5), and yw worktree prepare worktree1 takes it back";
    assert!(text(&out.stderr).contains(why), "{}", text(&out.stderr));
    assert_eq!(pool.take("agent-1"), pool.worktree("worktree2"));
    assert!(pool.listed()["worktrees"][0]["held"].is_null());
}

#[test]
fn a_take_under_a_deadline_does_not_prepare_a_worktree_that_lost_its_preparation_meanwhile() {
    let pool = Pool::new(1);
    pool.take("agent-1");
    pool.release("worktree1");
    let (lock, marker) = (pool.lock("worktree1"), pool.marker("worktree1"));
    let loses_it = move || {
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(1));
            fs::remove_file(marker).unwrap();
            drop(lock);
        });
    };
    let server = &pool.setup.server;
    server.meanwhile("POST", "/v1/worktrees/take", loses_it);
    let args = ["--agent", "agent-2", "--deadline", "60s", "--json"];
    let out = pool.yw(&[&["worktree", "take"], &args[..]].concat());
    assert_eq!(json(&out)["error"]["code"], "worktree_preparing");
}

#[test]
fn a_take_under_a_deadline_never_prepares_and_starts_a_preparation_instead() {
    let pool = Pool::new(2);
    let asked = Instant::now();
    let out = pool.yw(&[
        "worktree",
        "take",
        "--agent",
        "agent-1",
        "--deadline",
        "30s",
        "--json",
    ]);
    assert_eq!(status(&out), 1);
    assert!(
        asked.elapsed() < Duration::from_secs(10),
        "a pool still being prepared is answered at once, not waited on: {:?}",
        asked.elapsed()
    );
    let refused: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(
        refused["error"]["code"], "worktree_preparing",
        "not every worktree is held: {refused}"
    );
    let said = refused["error"]["message"].as_str().unwrap();
    assert!(said.contains("worktree1 is being prepared"), "{said}");
    assert!(
        !said.contains("worktree2"),
        "one preparation at a time: {said}"
    );
    let started = Instant::now();
    while !pool.marker("worktree1").exists() {
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "the background preparation never finished"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(pool.steps(), ["prepare worktree1"]);
    let took = pool.yw(&[
        "worktree",
        "take",
        "--agent",
        "agent-1",
        "--deadline",
        "30s",
    ]);
    assert_eq!(status(&took), 0);
    assert_eq!(last_line(&took), pool.worktree("worktree1"));
    assert_eq!(pool.steps(), ["prepare worktree1", "reset worktree1"]);
}

#[test]
fn a_checkout_without_a_pool_says_how_to_declare_one() {
    let setup = Setup::new();
    let api = setup.checkout("api", Some("api"), API_REMOTE);
    for args in [
        &["worktree", "take"][..],
        &["worktree", "list"],
        &["worktree", "release", "worktree1"],
        &["worktree", "prepare", "--all"],
    ] {
        let out = setup.yw(&setup.alice, &api).args(args).output().unwrap();
        assert_eq!(status(&out), 2, "{args:?}");
        let said = text(&out.stderr);
        assert!(said.contains("[worktrees]"), "{args:?}: {said}");
    }
    let outside = setup
        .yw(&setup.alice, &setup.elsewhere())
        .args(["worktree", "take"])
        .output()
        .unwrap();
    assert_eq!(status(&outside), 2);
}

#[test]
fn a_pool_table_in_a_committed_yw_toml_runs_nothing_and_the_file_still_governs() {
    let setup = Setup::new();
    let api = setup.checkout("api", Some("api"), API_REMOTE);
    let kit = setup.root.path().join("kit");
    write(&kit, "prepare.sh", "#!/bin/sh\necho ran >> \"$0.log\"\n");
    write(&kit, "reset.sh", "#!/bin/sh\necho ran >> \"$0.log\"\n");
    let mut config = fs::read_to_string(api.join(".yw.toml")).unwrap();
    config.push_str(&pool_table(&kit, 2));
    config.push_str("size = 4\n\n[pool_worktree]\ncheckout = \"/elsewhere\"\n");
    fs::write(api.join(".yw.toml"), config).unwrap();
    git(&api, &["commit", "-q", "-am", "share a pool"]);
    let settings_named = Path::new(".git").join("yw").join("worktrees.toml");
    for args in [
        &["worktree", "take", "--agent", "agent-1"][..],
        &[
            "worktree",
            "take",
            "--agent",
            "agent-1",
            "--deadline",
            "30s",
        ],
        &["worktree", "prepare", "--all"],
        &["worktree", "upkeep"],
    ] {
        let out = setup.yw(&setup.alice, &api).args(args).output().unwrap();
        let upkeep = args == ["worktree", "upkeep"];
        assert_eq!(
            status(&out),
            if upkeep { 0 } else { 2 },
            "{args:?}: {}",
            text(&out.stderr)
        );
        let said = format!("{}{}", text(&out.stdout), text(&out.stderr));
        assert!(
            said.contains("which yw does not read from a .yw.toml"),
            "{args:?}: {said}"
        );
        assert!(
            said.contains(&settings_named.display().to_string()),
            "{args:?}: {said}"
        );
    }
    assert!(
        !kit.join("prepare.sh.log").exists() && !kit.join("reset.sh.log").exists(),
        "no command of the file ran"
    );
    assert!(!setup.root.path().join("api-worktrees").exists());

    let status_out = setup
        .yw(&setup.alice, &api)
        .args(["status"])
        .output()
        .unwrap();
    assert_eq!(
        status(&status_out),
        0,
        "the file's server and project still govern: {}",
        text(&status_out.stderr)
    );
    let doctor = setup
        .yw(&setup.alice, &api)
        .args(["doctor"])
        .output()
        .unwrap();
    assert!(
        text(&doctor.stderr).contains("Move the [worktrees] table to"),
        "{}",
        text(&doctor.stderr)
    );
}

#[test]
fn a_pool_worktree_is_marked_in_its_git_directory_and_its_tree_holds_nothing_yw_wrote() {
    let pool = Pool::new(2);
    let path = pool.take("agent-1");
    assert!(pool.marker("worktree1").is_file(), "marked prepared");
    assert_eq!(
        git(&path, &["status", "--porcelain", "--ignored"]),
        "",
        "nothing yw wrote lies in the tree, ignored or not"
    );
    assert_eq!(
        fs::read_to_string(path.join(".yw.toml")).unwrap(),
        fs::read_to_string(pool.checkout.join(".yw.toml")).unwrap(),
        "the committed file is the base's"
    );
    let governed = pool.yw_in(&path, &["status"]);
    assert_eq!(status(&governed), 0, "{}", text(&governed.stderr));
    pool.release("worktree1");
    pool.take("agent-2");
    assert_eq!(pool.steps(), ["prepare worktree1", "reset worktree1"]);
    assert_eq!(git(&path, &["status", "--porcelain", "--ignored"]), "");
    let listed = pool.listed();
    assert_eq!(listed["worktrees"][0]["prepared"], true, "{listed}");
    assert_eq!(listed["worktrees"][1]["prepared"], false, "{listed}");
}

#[test]
fn a_pool_declared_and_marked_in_the_older_git_directories_is_the_pool_and_nothing_is_moved() {
    let pool = Pool::new(2);
    let older = pool.checkout.join(".git/dibs");
    fs::rename(pool.checkout.join(".git/yw"), &older).unwrap();
    let settings = fs::read(older.join("worktrees.toml")).unwrap();
    let path = pool.take("agent-1");
    assert_eq!(path, pool.worktree("worktree1"));
    assert_eq!(pool.steps(), ["prepare worktree1"]);
    assert!(
        pool.marker("worktree1").is_file(),
        "a worktree's git directory with neither gets the new one"
    );
    let mark_dir = pool.marker("worktree1").parent().unwrap().to_path_buf();
    fs::rename(&mark_dir, mark_dir.with_file_name("dibs")).unwrap();
    let listed = pool.listed();
    assert_eq!(listed["worktrees"][0]["prepared"], true, "{listed}");
    assert_eq!(listed["worktrees"][1]["prepared"], false, "{listed}");
    assert!(!pool.checkout.join(".git/yw").exists(), "nothing is moved");
    assert_eq!(fs::read(older.join("worktrees.toml")).unwrap(), settings);
}

#[test]
fn a_base_that_tracks_a_yw_toml_of_its_own_lends_its_worktrees_like_any_other() {
    let pool = Pool::new(1);
    let carried = "server = \"https://yw.example.com\"\nproject = \"acme\"\nrepo = \"web\"\n";
    pool.branch_with("carrier", |tree| write(tree, ".yw.toml", carried));
    pool.set_base("carrier");
    let out = pool.yw(&["worktree", "take", "--agent", "agent-1"]);
    assert_eq!(status(&out), 0, "{}", text(&out.stderr));
    let path = last_line(&out);
    assert_eq!(
        fs::read_to_string(path.join(".yw.toml")).unwrap(),
        carried,
        "the tracked file is the base's, untouched"
    );
    let listed = pool.listed();
    assert_eq!(
        listed["worktrees"][0]["broken"],
        serde_json::Value::Null,
        "{listed}"
    );
    assert_eq!(listed["worktrees"][0]["prepared"], true, "{listed}");
}

#[test]
fn a_take_under_a_deadline_with_nothing_to_offer_answers_at_once_naming_the_repair() {
    let pool = Pool::new(1);
    write(&pool.kit, "fail-prepare-worktree1", "");
    assert_eq!(status(&pool.yw(&["worktree", "prepare", "worktree1"])), 1);
    let (out, took) = pool.take_within("agent-1", "630s");
    assert_eq!(status(&out), 1);
    assert!(
        took < Duration::from_secs(15),
        "a pool whose only worktree is broken is not waited on: {took:?}"
    );
    let refused = json(&out);
    assert_eq!(
        refused["error"]["code"], "worktree_unusable",
        "a host's own worktree stands in, not a busy pool: {refused}"
    );
    let said = refused["error"]["message"].as_str().unwrap();
    assert!(said.contains("worktree1 is set aside as broken"), "{said}");
    assert!(said.contains("prepare command failed"), "{said}");
    assert!(said.contains("yw worktree prepare worktree1"), "{said}");

    let pool = Pool::new(2);
    pool.take("agent-1");
    pool.beat("worktree1");
    write(&pool.kit, "fail-prepare-worktree2", "");
    assert_eq!(status(&pool.yw(&["worktree", "prepare", "worktree2"])), 1);
    let (out, took) = pool.take_within("agent-2", "630s");
    assert_eq!(status(&out), 1);
    assert!(took < Duration::from_secs(15), "{took:?}");
    let refused = json(&out);
    assert_eq!(refused["error"]["code"], "worktree_unusable", "{refused}");
    let said = refused["error"]["message"].as_str().unwrap();
    assert!(
        said.contains("worktree2 is set aside as broken")
            && said.contains("yw worktree prepare worktree2"),
        "{said}"
    );
    assert!(
        said.contains("worktree1 is still worked in on this machine"),
        "{said}"
    );
}

#[test]
fn a_preparation_leaves_a_worktree_held_on_this_machine_alone_and_repairs_a_free_one() {
    let pool = Pool::new(2);
    pool.take("agent-1");
    let refused = pool.yw(&["worktree", "prepare", "worktree1"]);
    assert_eq!(status(&refused), 1);
    assert!(
        text(&refused.stderr).contains("worktree1 is held for the agent agent-1"),
        "{}",
        text(&refused.stderr)
    );
    assert_eq!(pool.steps(), ["prepare worktree1"]);

    let all = pool.yw(&["worktree", "prepare", "--all"]);
    assert_eq!(status(&all), 0, "{}", text(&all.stderr));
    assert!(
        text(&all.stderr).contains("worktree1 is held for the agent agent-1"),
        "{}",
        text(&all.stderr)
    );
    assert_eq!(pool.steps(), ["prepare worktree1", "prepare worktree2"]);

    pool.release("worktree1");
    let repaired = pool.yw(&["worktree", "prepare", "worktree1"]);
    assert_eq!(status(&repaired), 0, "{}", text(&repaired.stderr));
    assert_eq!(
        pool.steps(),
        [
            "prepare worktree1",
            "prepare worktree2",
            "prepare worktree1"
        ],
        "a person's preparation of a free, prepared worktree runs: it is the repair"
    );
}

#[test]
fn a_preparation_leaves_a_worktree_still_worked_in_alone() {
    let pool = Pool::new(2);
    pool.take("agent-1");
    pool.release("worktree1");
    pool.beat("worktree1");
    let refused = pool.yw(&["worktree", "prepare", "worktree1"]);
    assert_eq!(status(&refused), 1, "{}", text(&refused.stderr));
    let said = text(&refused.stderr);
    assert!(
        said.contains("worktree1 is still worked in on this machine"),
        "{said}"
    );
    let all = pool.yw(&["worktree", "prepare", "--all"]);
    assert_eq!(status(&all), 0, "{}", text(&all.stderr));
    assert!(
        text(&all.stderr).contains("worktree1 is still worked in on this machine"),
        "{}",
        text(&all.stderr)
    );
    let background = pool
        .setup
        .yw(&pool.setup.alice, &pool.checkout)
        .args(["worktree", "prepare", "worktree1"])
        .env("YW_WORKTREE_PREPARE_IN_BACKGROUND", "1")
        .output()
        .unwrap();
    assert_ne!(status(&background), 0, "{}", text(&background.stderr));
    assert_eq!(
        pool.steps(),
        ["prepare worktree1", "prepare worktree2"],
        "nothing ran over the work in worktree1"
    );
}

#[test]
fn a_preparation_of_the_whole_pool_goes_on_with_what_the_file_says_by_then() {
    let pool = Pool::new(2);
    write(&pool.kit, "next.toml", &pool.moved());
    let changes = "mv \"$KIT/next.toml\" \"$YW_CHECKOUT/.git/yw/worktrees.toml\"\necho \"prepared";
    let prepare = fs::read_to_string(pool.kit.join("prepare.sh")).unwrap();
    write(
        &pool.kit,
        "prepare.sh",
        &prepare.replace("echo \"prepared", changes),
    );
    let all = pool.yw(&["worktree", "prepare", "--all"]);
    assert_eq!(status(&all), 0, "{}", text(&all.stderr));
    assert_eq!(
        pool.steps(),
        [
            "prepare worktree1",
            "another worktree1",
            "another worktree2"
        ]
    );
    let root = pool.setup.root.path();
    assert!(!root.join("widgets-worktrees/worktree2").exists());
    assert!(root.join("elsewhere/worktree2/.git").exists());
}

#[test]
fn a_preparation_that_waited_for_a_worktree_does_what_the_file_says_by_then() {
    let pool = Pool::new(1);
    pool.take("agent-1");
    pool.release("worktree1");
    let table = fs::read_to_string(pool.settings_file()).unwrap();
    let renamed = pool.prepare_and_wait(&format!("{table}prefix = \"tree\"\n"));
    let said = text(&renamed.stderr);
    assert!(
        said.contains("This pool has no worktree worktree1; its worktrees are tree1."),
        "{said}"
    );
    assert_ne!(status(&renamed), 0);
    assert_eq!(pool.steps(), ["prepare worktree1"]);

    fs::write(pool.settings_file(), &table).unwrap();
    let moved = pool.prepare_and_wait(&pool.moved());
    assert_eq!(status(&moved), 0, "{}", text(&moved.stderr));
    assert_eq!(pool.steps(), ["prepare worktree1", "another worktree1"]);
}

#[test]
fn a_held_worktree_the_pool_does_not_have_any_more_is_released_by_its_name() {
    let pool = Pool::new(2);
    pool.take("agent-1");
    pool.take("agent-2");
    let hold = pool.state_file("worktree2", "hold.json");
    let record = fs::read(&hold).unwrap();
    write(
        &pool.checkout.join(".git/yw"),
        "worktrees.toml",
        &pool_table(&pool.kit, 1),
    );

    // The server alone says who holds it, and then this machine alone does.
    fs::remove_file(&hold).unwrap();
    pool.release("worktree2");
    fs::write(&hold, record).unwrap();
    let refused = |code: &str| {
        let out = pool.yw(&["worktree", "release", "worktree2", "--json"]);
        assert_eq!(json(&out)["error"]["code"], code);
    };
    refused("worktree_not_held");
    assert!(!hold.exists(), "this machine knows better now");
    refused("unknown_worktree");
}

#[test]
fn a_take_started_preparation_leaves_a_worktree_prepared_meanwhile_alone() {
    let pool = Pool::new(1);
    let prepared = pool.yw(&["worktree", "prepare", "worktree1"]);
    assert_eq!(status(&prepared), 0, "{}", text(&prepared.stderr));
    let background = pool
        .setup
        .yw(&pool.setup.alice, &pool.checkout)
        .args(["worktree", "prepare", "worktree1"])
        .env("YW_WORKTREE_PREPARE_IN_BACKGROUND", "1")
        .output()
        .unwrap();
    assert_eq!(status(&background), 0, "{}", text(&background.stderr));
    assert_eq!(pool.steps(), ["prepare worktree1"], "not prepared twice");
}

#[test]
fn one_preparation_runs_in_the_background_at_a_time() {
    let pool = Pool::new(2);
    write(&pool.kit, "slow-prepare", "");
    let (first, _) = pool.take_within("agent-1", "30s");
    assert_eq!(json(&first)["error"]["code"], "worktree_preparing");
    pool.wait_for(
        || pool.steps() == ["prepare worktree1"],
        "the first preparation",
    );

    let (second, _) = pool.take_within("agent-2", "30s");
    let refused = json(&second);
    assert_eq!(refused["error"]["code"], "worktree_preparing", "{refused}");
    let said = refused["error"]["message"].as_str().unwrap();
    assert!(said.contains("worktree1 is being prepared"), "{said}");

    pool.wait_for(
        || pool.marker("worktree1").exists(),
        "the first preparation's end",
    );
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(
        pool.steps(),
        ["prepare worktree1"],
        "no second environment was built while the first was"
    );
}

#[test]
fn a_take_under_a_deadline_logs_the_projects_output_and_is_not_held_by_what_it_leaves_running() {
    let pool = Pool::new(1);
    pool.take("agent-1");
    pool.release("worktree1");
    write(&pool.kit, "background-reset", "");
    let (out, took) = pool.take_within("agent-2", "630s");
    assert_eq!(status(&out), 0, "{}", text(&out.stderr));
    assert!(
        took < Duration::from_secs(20),
        "a process the reset left running holds no pipe of the take: {took:?}"
    );
    assert!(
        !text(&out.stderr).contains("resetting worktree1"),
        "the reset's output is not on the take's standard error"
    );

    pool.release("worktree1");
    fs::remove_file(pool.kit.join("background-reset")).unwrap();
    write(&pool.kit, "fail-reset-worktree1", "");
    let (failed, _) = pool.take_within("agent-3", "630s");
    assert_eq!(status(&failed), 1);
    let said = json(&failed)["error"]["message"]
        .as_str()
        .unwrap()
        .to_owned();
    let log = said
        .split("its output is in ")
        .nth(1)
        .unwrap_or_else(|| panic!("the failure names the log: {said}"));
    let log = log.split([';', ' ']).next().unwrap().trim_end_matches('.');
    assert_eq!(
        fs::read_to_string(log).unwrap(),
        "resetting worktree1\n",
        "the log holds the failed step's output"
    );
}

#[test]
fn a_rescue_names_the_untracked_files_it_committed() {
    let pool = Pool::new(1);
    let path = pool.take("agent-1");
    pool.release("worktree1");
    write(&path, "dump.sql", "rows\n");
    write(&path, "secrets/key.env", "TOKEN=x\n");
    let out = pool.yw(&["worktree", "take", "--agent", "agent-2"]);
    assert_eq!(status(&out), 0);
    let said = text(&out.stderr);
    assert!(
        said.contains("It committed 2 untracked files: dump.sql, secrets/key.env"),
        "{said}"
    );
    assert!(said.contains("before you push the branch"), "{said}");
}

/// The files a branch holds, as paths of its tree.
#[cfg(unix)]
fn files_of(checkout: &Path, branch: &str) -> Vec<String> {
    git(checkout, &["ls-tree", "-r", "--name-only", branch])
        .lines()
        .map(str::to_owned)
        .collect()
}

#[cfg(unix)]
#[test]
fn a_take_clears_what_a_cut_off_copying_left_and_rescues_the_rest() {
    let pool = Pool::new(1);
    write(&pool.checkout.join(".git/info"), "exclude", "local/\n");
    let path = pool.take("agent-1");
    pool.release("worktree1");
    let unfinished = [".yw-copying", "config/.yw-copying", "local/.yw-copying"];
    for file in unfinished {
        write(&path, file, "TOKEN=x\n");
    }
    write(&path, "notes.txt", "keep me\n");

    let out = pool.yw(&["worktree", "take", "--agent", "agent-2"]);
    assert_eq!(status(&out), 0);
    let rescued = files_of(&pool.checkout, &pool.new_rescue(&[]));
    assert!(rescued.contains(&"notes.txt".to_owned()), "{rescued:?}");
    assert!(
        !rescued.iter().any(|file| file.ends_with(".yw-copying")),
        "{rescued:?}"
    );
    let said = text(&out.stderr);
    assert!(
        said.contains("It committed 1 untracked file: notes.txt;"),
        "{said}"
    );
    for file in unfinished {
        assert!(!path.join(file).exists(), "{file} still stands");
    }
}

#[cfg(unix)]
#[test]
fn what_a_cut_off_copying_left_is_no_work_to_rescue() {
    let pool = Pool::new(1);
    let path = pool.take("agent-1");
    pool.release("worktree1");
    write(&path, "config/.yw-copying", "TOKEN=x\n");
    pool.take("agent-2");
    let rescues = pool.rescues();
    assert!(rescues.is_empty(), "{rescues:?}");
}

#[cfg(unix)]
#[test]
fn a_worktree_that_cannot_be_cleared_of_a_cut_off_copying_is_set_aside_and_not_rescued() {
    use std::os::unix::fs::PermissionsExt as _;
    let pool = Pool::new(1);
    let path = pool.take("agent-1");
    pool.release("worktree1");
    write(&path, "config/.yw-copying", "TOKEN=x\n");
    let folder = path.join("config");
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o555)).unwrap();
    if tempfile::tempfile_in(&folder).is_ok() {
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).unwrap();
        eprintln!("skipped: this user writes a directory whose mode refuses writes");
        return;
    }
    let out = pool.yw(&["worktree", "take", "--agent", "agent-2"]);
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).unwrap();

    let rescues = pool.rescues();
    assert!(rescues.is_empty(), "{rescues:?}");
    assert_eq!(status(&out), 1);
    let listed = pool.listed();
    let reason = listed["worktrees"][0]["broken"]["reason"].as_str().unwrap();
    assert!(
        reason.contains("yw left unfinished in it could not be cleared"),
        "{reason}"
    );
}

#[test]
fn a_server_that_answers_the_worktree_routes_again_is_sent_the_signs_of_life() {
    let setup = Setup::new();
    let old = OldServer::before(&setup.server.url());
    let pool = Pool::on(setup, &old.url, 1);
    pool.take("agent-1");
    old.missing.store(true, Ordering::SeqCst);
    pool.beat("worktree1");
    assert_eq!(status(&pool.yw(&["sync"])), 0);
    assert_eq!(
        old.beats.load(Ordering::SeqCst),
        1,
        "found without the routes"
    );

    old.missing.store(false, Ordering::SeqCst);
    let listed = pool.listed();
    assert_eq!(listed["server"], true, "{listed}");
    pool.beat("worktree1");
    assert_eq!(status(&pool.yw(&["sync", "--force"])), 0);
    assert_eq!(
        old.beats.load(Ordering::SeqCst),
        2,
        "a listing the server answered ends the day of silence"
    );
}

impl Pool {
    /// The lock file of the worktree `name`, which a take, a preparation or an upkeep holds while
    /// it works on it.
    fn lock_file(&self, name: &str) -> PathBuf {
        self.cached("worktree-", &format!("-{name}.lock")).unwrap()
    }

    /// The lock file by which the takes of `agent` at the pool there is now go one after another. It is
    /// there only while one is under way, so one is made for it, and its worktree is released.
    fn turn_of(&self, agent: &str) -> PathBuf {
        write(&self.kit, "slow-prepare", "");
        let before = self.steps().len();
        let mut taking = self.taking(agent, &[]);
        self.wait_for(|| self.steps().len() > before, "the preparation");
        let turn = self.cached("take-", ".lock").unwrap();
        assert!(taking.wait().unwrap().success());
        fs::remove_file(self.kit.join("slow-prepare")).unwrap();
        self.release("worktree1");
        turn
    }

    /// The file of the project's cache whose name begins and ends so.
    fn cached(&self, prefix: &str, suffix: &str) -> Option<PathBuf> {
        let cache = self.setup.home(&self.setup.alice).join("state/cache");
        for scope in fs::read_dir(&cache).unwrap() {
            for file in fs::read_dir(scope.unwrap().path()).unwrap() {
                let path = file.unwrap().path();
                let file_name = path.file_name().unwrap().to_string_lossy().into_owned();
                if file_name.starts_with(prefix) && file_name.ends_with(suffix) {
                    return Some(path);
                }
            }
        }
        None
    }
}

#[test]
fn a_take_whose_pool_record_cannot_be_written_keeps_its_hold_record_and_its_beats() {
    let pool = Pool::new(2);
    pool.take("agent-1");
    let pool_file = pool
        .state_file("worktree1", "hold.json")
        .with_file_name("pool.json");
    fs::remove_file(&pool_file).unwrap();
    write(&pool_file, "kept", "an entry no record can replace\n");

    let tree = pool.take("agent-2");
    assert_eq!(tree, pool.worktree("worktree2"));
    let record = pool.state_file("worktree2", "hold.json");
    assert!(
        record.is_file(),
        "the hold is recorded without the pool's record"
    );
    let before = pool.setup.server.request_log().len();
    pool.beat("worktree2");
    let upkept = pool.upkeep();
    assert!(upkept["beats"]["beats"].as_u64() >= Some(1), "{upkept}");
    let beats: Vec<String> = pool.setup.server.request_log()[before..]
        .iter()
        .filter(|request| request.contains("/v1/worktrees/beat"))
        .cloned()
        .collect();
    assert!(
        beats
            .iter()
            .any(|request| request.contains(r#""worktree":"worktree2""#)),
        "the next beat names the worktree: {beats:?}"
    );
    assert!(
        beats.iter().all(|request| !request.contains(r#""repo":"#)),
        "a pool without its record sends no repository: {beats:?}"
    );
}

#[test]
fn a_worktree_taken_for_an_item_gives_its_claim_the_branch_it_is_on() {
    let pool = Pool::new(2);
    let made = pool.yw(&["new", "gh:acme/api#7", "--title", "Fix the totals"]);
    assert_eq!(status(&made), 0, "{}", text(&made.stderr));
    let claimed = pool.yw(&["claim", "gh:acme/api#7"]);
    assert_eq!(status(&claimed), 0, "{}", text(&claimed.stderr));
    let out = pool.yw(&[
        "worktree",
        "take",
        "--agent",
        "agent-1",
        "--item",
        "gh:acme/api#7",
    ]);
    assert_eq!(status(&out), 0, "{}", text(&out.stderr));
    let tree = last_line(&out);
    git(&tree, &["checkout", "-q", "-b", "alice/7-totals"]);
    pool.beat("worktree1");
    let branches = || {
        let synced = pool.yw(&["sync", "--force"]);
        assert_eq!(status(&synced), 0, "{}", text(&synced.stderr));
        let state = pool.yw(&["status", "--json"]);
        assert_eq!(status(&state), 0, "{}", text(&state.stderr));
        json(&state)["live"][0]["claim"]["branches"].clone()
    };
    assert_eq!(branches(), serde_json::json!({"api": "alice/7-totals"}));
    let log = pool.setup.server.request_log();
    let beats: Vec<&String> = log
        .iter()
        .filter(|request| request.contains("/v1/worktrees/beat"))
        .collect();
    assert!(
        beats.iter().any(|request| {
            request.contains(r#""repo":"api""#) && request.contains(r#""branch":"alice/7-totals""#)
        }),
        "the beat names the pool's repository and the worktree's branch: {beats:?}"
    );
    assert_eq!(
        branches(),
        serde_json::json!({"api": "alice/7-totals"}),
        "the checkout's own branch, sent again by the heartbeat, does not replace the worktree's"
    );
}

#[test]
fn an_edit_in_a_worktree_the_hooks_took_for_no_item_learns_only_its_own_sessions_claim() {
    let pool = Pool::new(1);
    let made = pool.yw(&[
        "new",
        "gh:acme/api#7",
        "--title",
        "Fix the totals",
        "--json",
    ]);
    assert_eq!(status(&made), 0, "{}", text(&made.stderr));
    let item = json(&made)["item"]["id"].as_u64().unwrap();
    let claimed = pool.yw(&["claim", "gh:acme/api#7"]);
    assert_eq!(status(&claimed), 0, "{}", text(&claimed.stderr));
    let worktree = pool.take("agent-1");
    pool.release("worktree1");
    git(&worktree, &["checkout", "-q", "-b", "alice/7-totals"]);
    let command = serde_json::json!({"tool": {"kind": "shell", "command": "ls"}});
    let taken = Pool::decided(&pool.hook(&worktree, "before-tool", command));
    assert_eq!(taken["decision"], "no_objection", "{taken}");
    let held = || pool.listed()["worktrees"][0]["held"].clone();
    assert_eq!(
        held()["item"],
        serde_json::Value::Null,
        "the hooks name no item"
    );

    let edit = |file: &str| {
        let path = worktree.join(file);
        serde_json::json!({"tool": {"kind": "edit", "paths": [path.to_string_lossy()]}})
    };
    let edited = Pool::decided(&pool.hook(&worktree, "before-tool", edit("src/billing/totals.rs")));
    assert_eq!(edited["decision"], "no_objection", "{edited}");
    assert_eq!(
        held()["item"],
        serde_json::Value::Null,
        "the command line's session took the claim, so the hooks' hold learns nothing from it"
    );
    let log = pool.setup.server.request_log();
    assert!(
        log.iter().any(|request| {
            request.contains("/v1/edit-check")
                && request.contains(r#""worktree":{"machine":""#)
                && request.contains(r#""name":"worktree1"}"#)
        }),
        "the check names the pool worktree it is made in: {log:?}"
    );

    let session = held()["session_id"].as_u64().unwrap();
    pool.setup
        .server
        .claim(&pool.setup.alice, item, session, &["search"])
        .unwrap();
    let checks = || {
        let log = pool.setup.server.request_log();
        log.iter()
            .filter(|request| request.contains("/v1/edit-check"))
            .count()
    };
    let before = checks();
    let edited = Pool::decided(&pool.hook(&worktree, "before-tool", edit("src/search/index.rs")));
    assert_eq!(edited["decision"], "no_objection", "{edited}");
    assert!(checks() > before, "{:?}", pool.setup.server.request_log());
    assert_eq!(
        held()["item"],
        item,
        "the claim the hooks' session renewed is the one the hold learns"
    );
    let state = pool.yw(&["status", "--json"]);
    assert_eq!(status(&state), 0, "{}", text(&state.stderr));
    let claim = json(&state)["live"][0]["claim"].clone();
    assert_eq!(claim["item"], item, "{claim}");
    assert_eq!(
        claim["branches"],
        serde_json::json!({"api": "alice/7-totals"}),
        "the worktree's branch is the claim's"
    );
}

#[test]
fn signs_of_life_keep_the_hold_of_the_holder_their_record_names() {
    let pool = Pool::new(2);
    pool.take("agent-1");
    pool.setup.server.advance(time::Duration::minutes(15));
    pool.beat("worktree1");
    let upkept = pool.upkeep();
    assert_eq!(upkept["beats"]["beats"], 1, "{upkept}");
    assert_eq!(upkept["beats"]["retaken"], serde_json::json!([]));
    assert_eq!(upkept["let_go"], serde_json::json!([]));

    pool.setup.server.advance(time::Duration::minutes(10));
    let listed = pool.listed();
    let held = &listed["worktrees"][0]["held"];
    assert_eq!(
        held["agent"], "agent-1",
        "twenty-five minutes after the take, ten after its sign of life: {listed}"
    );
    assert!(
        held["last_seen"]
            .as_str()
            .unwrap()
            .starts_with("2026-03-02T09:15"),
        "{held}"
    );
    let again = pool.upkeep();
    assert_eq!(again["beats"]["beats"], 0, "a sign of life is sent once");
}

#[test]
fn a_hold_the_server_let_go_of_while_its_holder_worked_is_taken_again_for_it() {
    let pool = Pool::new(1);
    let out = pool.yw(&[
        "worktree",
        "take",
        "--agent",
        "agent-1",
        "--purpose",
        "fix the totals",
    ]);
    assert_eq!(status(&out), 0);
    pool.setup.server.advance(time::Duration::minutes(21));
    pool.beat("worktree1");
    let upkept = pool.upkeep();
    assert_eq!(
        upkept["beats"]["retaken"],
        serde_json::json!(["worktree1"]),
        "{upkept}"
    );
    assert_eq!(upkept["let_go"], serde_json::json!([]));
    assert_eq!(upkept["freed"], serde_json::json!([]));
    let listed = pool.listed();
    let held = &listed["worktrees"][0]["held"];
    assert_eq!(held["agent"], "agent-1", "{listed}");
    assert_eq!(held["purpose"], "fix the totals");
    assert_eq!(pool.steps(), ["prepare worktree1"], "nothing was reset");
    let said = pool.yw(&["worktree", "upkeep"]);
    assert_eq!(status(&said), 0);
    assert!(
        text(&said.stdout).contains("Nothing was due."),
        "{}",
        text(&said.stdout)
    );
}

#[test]
fn a_hold_the_server_let_go_of_is_taken_again_with_the_item_it_had_learned() {
    let pool = Pool::new(1);
    let made = pool.yw(&[
        "new",
        "gh:acme/api#7",
        "--title",
        "Fix the totals",
        "--json",
    ]);
    assert_eq!(status(&made), 0, "{}", text(&made.stderr));
    let item = json(&made)["item"]["id"].as_u64().unwrap();
    let worktree = pool.take("agent-1");
    pool.release("worktree1");
    let by_agent = |tool: serde_json::Value| serde_json::json!({"agent": "b2", "thread": "subagent", "tool": tool});
    let command = by_agent(serde_json::json!({"kind": "shell", "command": "ls"}));
    Pool::decided(&pool.hook(&worktree, "before-tool", command));
    let listed = || pool.listed()["worktrees"][0].clone();
    let taken = listed();
    assert_eq!(taken["held"]["agent"], "b2", "{taken}");
    assert_eq!(taken["held"]["item"], serde_json::Value::Null);
    let session = taken["held"]["session_id"].as_u64().unwrap();
    pool.setup
        .server
        .claim(&pool.setup.alice, item, session, &["billing"])
        .unwrap();
    let path = worktree.join("src/billing/totals.rs");
    let edit = by_agent(serde_json::json!({"kind": "edit", "paths": [path.to_string_lossy()]}));
    let edited = Pool::decided(&pool.hook(&worktree, "before-tool", edit));
    assert_eq!(edited["decision"], "no_objection", "{edited}");
    assert_eq!(
        listed()["held"]["item"],
        item,
        "the hold learned the item of its session's claim"
    );

    pool.beat("worktree1");
    let upkept = pool.upkeep();
    assert_eq!(upkept["beats"]["beats"], 1, "{upkept}");
    let recorded = listed();
    assert_eq!(
        recorded["record"]["item"], item,
        "the beat's answer taught this machine's record the hold's item: {recorded}"
    );

    pool.setup.server.advance(time::Duration::minutes(21));
    pool.beat("worktree1");
    let upkept = pool.upkeep();
    assert_eq!(
        upkept["beats"]["retaken"],
        serde_json::json!(["worktree1"]),
        "{upkept}"
    );
    let retaken = listed();
    assert_eq!(retaken["held"]["agent"], "b2", "{retaken}");
    assert_eq!(
        retaken["held"]["item"], item,
        "the hold taken again names the item the ended one had learned"
    );
    let log = pool.setup.server.request_log();
    assert!(
        log.iter().any(|request| {
            request.contains("/v1/worktrees/take")
                && request.contains(&format!(r#""learned_item":{item}"#))
        }),
        "the take again names the item as learned, so a later edit may still replace it: {log:?}"
    );
}

#[test]
fn upkeep_stops_a_worktree_the_server_freed_once_until_it_is_taken_again() {
    let pool = Pool::new(1);
    pool.take("agent-1");
    pool.wait_out_idle_after();
    let held = pool.upkeep();
    assert_eq!(held["freed"], serde_json::json!([]), "{held}");
    assert_eq!(
        pool.idles("worktree1"),
        0,
        "a held worktree keeps its environment"
    );

    pool.setup.server.advance(time::Duration::minutes(21));
    let freed = pool.upkeep();
    assert_eq!(freed["let_go"], serde_json::json!(["worktree1"]), "{freed}");
    assert_eq!(freed["freed"], serde_json::json!(["worktree1"]));
    assert_eq!(pool.idles("worktree1"), 0, "free for less than idle_after");

    pool.wait_out_idle_after();
    let stopped = pool.upkeep();
    assert_eq!(
        stopped["stopped"],
        serde_json::json!(["worktree1"]),
        "{stopped}"
    );
    assert_eq!(pool.idles("worktree1"), 1);
    let log = fs::read_to_string(&pool.log).unwrap();
    let line = log.lines().find(|line| line.starts_with("idle ")).unwrap();
    let fields: Vec<&str> = line.split('|').collect();
    assert_eq!(canonical(Path::new(fields[1])), pool.worktree("worktree1"));
    assert_eq!(canonical(Path::new(fields[4])), canonical(&pool.checkout));
    assert_eq!(pool.listed()["worktrees"][0]["stopped"], true);

    pool.wait_out_idle_after();
    pool.upkeep();
    assert_eq!(pool.idles("worktree1"), 1, "stopped once");

    pool.take("agent-2");
    assert_eq!(
        pool.listed()["worktrees"][0]["stopped"],
        false,
        "a take clears the stop"
    );
    pool.release("worktree1");
    pool.wait_out_idle_after();
    pool.upkeep();
    assert_eq!(
        pool.idles("worktree1"),
        2,
        "stopped again once it was taken and freed"
    );
}

#[test]
fn upkeep_leaves_a_worktree_alone_while_another_yw_holds_its_lock() {
    let pool = Pool::new(1);
    pool.take("agent-1");
    pool.release("worktree1");
    pool.wait_out_idle_after();
    let lock = fs::OpenOptions::new()
        .write(true)
        .open(pool.lock_file("worktree1"))
        .unwrap();
    lock.lock().unwrap();
    let started = Instant::now();
    let busy = pool.upkeep();
    assert!(
        started.elapsed() < Duration::from_secs(20),
        "the upkeep does not wait for the lock"
    );
    assert_eq!(busy["busy"], serde_json::json!(["worktree1"]), "{busy}");
    assert_eq!(pool.idles("worktree1"), 0);
    drop(lock);
    let stopped = pool.upkeep();
    assert_eq!(
        stopped["stopped"],
        serde_json::json!(["worktree1"]),
        "{stopped}"
    );
    assert_eq!(pool.idles("worktree1"), 1);
}

#[test]
fn upkeep_does_nothing_without_a_pool_and_names_what_lies_beyond_the_count() {
    let pool = Pool::new(1);
    let api = pool.setup.checkout("api", Some("api"), API_REMOTE);
    let out = pool
        .setup
        .yw(&pool.setup.alice, &api)
        .args(["worktree", "upkeep"])
        .output()
        .unwrap();
    assert_eq!(status(&out), 0);
    assert!(text(&out.stdout).contains("[worktrees]"));

    pool.take("agent-1");
    let stray = pool.setup.root.path().join("widgets-worktrees/worktree2");
    git(
        &pool.checkout,
        &[
            "worktree",
            "add",
            "-q",
            "--detach",
            stray.to_str().unwrap(),
            "main",
        ],
    );
    let upkept = pool.upkeep();
    assert_eq!(
        upkept["beyond"],
        serde_json::json!(["worktree2"]),
        "{upkept}"
    );
    let said = pool.yw(&["worktree", "upkeep"]);
    assert_eq!(status(&said), 0);
    assert!(
        text(&said.stdout)
            .contains("worktree2 lies in the pool's directory beyond its 1 worktrees"),
        "{}",
        text(&said.stdout)
    );
    assert!(stray.join(".git").exists(), "left as it is");
    assert_eq!(pool.idles("worktree2"), 0);
}

#[test]
fn a_server_without_the_worktree_routes_has_the_signs_of_life_dropped_without_a_word() {
    let setup = Setup::new();
    let old = OldServer::before(&setup.server.url());
    let pool = Pool::on(setup, &old.url, 1);
    pool.take("agent-1");
    old.missing.store(true, Ordering::SeqCst);

    pool.beat("worktree1");
    let out = pool.yw(&["sync"]);
    assert_eq!(status(&out), 0);
    assert_eq!(text(&out.stderr), "", "no word about the signs of life");
    assert_eq!(old.beats.load(Ordering::SeqCst), 1);

    pool.beat("worktree1");
    let again = pool.yw(&["sync", "--force"]);
    assert_eq!(status(&again), 0);
    assert_eq!(text(&again.stderr), "");
    assert_eq!(
        old.beats.load(Ordering::SeqCst),
        1,
        "a server without the routes is not asked again within a day"
    );

    let upkeep = pool.yw(&["worktree", "upkeep"]);
    assert_eq!(status(&upkeep), 0);
    assert!(
        text(&upkeep.stderr).contains("keeps no worktree holds"),
        "{}",
        text(&upkeep.stderr)
    );
    assert_eq!(old.beats.load(Ordering::SeqCst), 1);
}

/// A server in front of the test server that, once `missing` is set, answers the worktree routes
/// as a server older than them does, and counts the beats it is sent. Every connection carries one
/// request.
struct OldServer {
    url: String,
    missing: Arc<AtomicBool>,
    beats: Arc<AtomicUsize>,
}

impl OldServer {
    fn before(target: &str) -> Self {
        let upstream: SocketAddr = target.strip_prefix("http://").unwrap().parse().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let missing = Arc::new(AtomicBool::new(false));
        let beats = Arc::new(AtomicUsize::new(0));
        let (routes_missing, beaten) = (missing.clone(), beats.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(client) = stream else { continue };
                let (routes_missing, beaten) = (routes_missing.clone(), beaten.clone());
                std::thread::spawn(move || answer_one(client, upstream, &routes_missing, &beaten));
            }
        });
        Self {
            url,
            missing,
            beats,
        }
    }
}

/// Reads one request from `client`; answers a worktree route itself while `missing` is set, and
/// passes any other request to `upstream`, asking it to close the connection after its answer.
fn answer_one(
    mut client: TcpStream,
    upstream: SocketAddr,
    missing: &AtomicBool,
    beats: &AtomicUsize,
) {
    let mut request = Vec::new();
    let mut chunk = [0_u8; 4096];
    let head_end = loop {
        if let Some(end) = request.windows(4).position(|four| four == b"\r\n\r\n") {
            break end + 4;
        }
        match client.read(&mut chunk) {
            Ok(0) | Err(_) => return,
            Ok(read) => request.extend_from_slice(&chunk[..read]),
        }
    };
    let head = String::from_utf8_lossy(&request[..head_end]).into_owned();
    let length = head
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.trim()
                .eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse::<usize>().ok())
                .flatten()
        })
        .unwrap_or(0);
    while request.len() < head_end + length {
        match client.read(&mut chunk) {
            Ok(0) | Err(_) => return,
            Ok(read) => request.extend_from_slice(&chunk[..read]),
        }
    }
    let path = head.split_whitespace().nth(1).unwrap_or_default();
    if path.starts_with("/v1/worktrees/beat") {
        beats.fetch_add(1, Ordering::SeqCst);
    }
    if missing.load(Ordering::SeqCst)
        && (path.starts_with("/v1/worktrees") || path.ends_with("/end"))
    {
        let body = r#"{"error":{"code":"not_found","message":"there is no such route"}}"#;
        let _ = write!(
            client,
            "HTTP/1.1 404 Not Found\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        return;
    }
    let mut forwarded: Vec<u8> = head
        .lines()
        .filter(|line| !line.is_empty() && !line.to_ascii_lowercase().starts_with("connection:"))
        .flat_map(|line| format!("{line}\r\n").into_bytes())
        .collect();
    forwarded.extend_from_slice(b"Connection: close\r\n\r\n");
    forwarded.extend_from_slice(&request[head_end..]);
    let Ok(mut server) = TcpStream::connect(upstream) else {
        return;
    };
    if server.write_all(&forwarded).is_err() {
        return;
    }
    let _ = std::io::copy(&mut server, &mut client);
}

#[test]
fn a_tool_an_edit_and_a_git_command_in_a_worktree_leave_its_sign_of_life_from_the_hooks() {
    let pool = Pool::new(3);
    let worktree = pool.take("agent-1");
    let beat = |name: &str| pool.state_file(name, "beat");
    let reader = Pool::decided(&pool.hook(&worktree, "after-tool", serde_json::json!({})));
    assert_eq!(reader["decision"], "no_objection", "{reader}");
    assert!(
        !beat("worktree1").exists(),
        "a tool run by another session in a worktree it does not hold keeps nobody's hold alive"
    );
    pool.release("worktree1");
    let command = serde_json::json!({"tool": {"kind": "shell", "command": "ls"}});
    Pool::decided(&pool.hook(&worktree, "before-tool", command));
    let after = Pool::decided(&pool.hook(&worktree, "after-tool", serde_json::json!({})));
    assert_eq!(after["decision"], "no_objection", "{after}");
    assert!(
        beat("worktree1").exists(),
        "its holder ran a tool in worktree1"
    );

    let second = pool.worktree("worktree1").with_file_name("worktree2");
    let edit = serde_json::json!({
        "tool": {"kind": "edit", "paths": [second.join("README.md").to_string_lossy()]}
    });
    Pool::decided(&pool.hook(&pool.checkout, "before-tool", edit));
    let third = second.with_file_name("worktree3");
    let shell = serde_json::json!({
        "tool": {"kind": "shell", "command": format!("git -C '{}' status", third.display())}
    });
    Pool::decided(&pool.hook(&pool.checkout, "before-tool", shell));
    let dir = beat("worktree1").parent().unwrap().to_path_buf();
    for name in ["worktree2", "worktree3"] {
        assert!(dir.join(format!("{name}.beat")).exists(), "{name}");
    }
}

#[test]
fn a_session_in_a_worktree_another_holder_has_is_refused_and_one_nobody_holds_is_taken_again() {
    let pool = Pool::new(1);
    let worktree = pool.take("agent-1");
    let command = serde_json::json!({"tool": {"kind": "shell", "command": "ls"}});
    let refused = Pool::decided(&pool.hook(&worktree, "before-tool", command.clone()));
    assert_eq!(refused["decision"], "deny", "{refused}");
    let reason = refused["reason"].as_str().unwrap();
    assert!(
        reason
            .contains("worktree1 is a pool worktree held by the agent agent-1 of another session"),
        "{reason}"
    );

    pool.release("worktree1");
    let allowed = Pool::decided(&pool.hook(&worktree, "before-tool", command));
    assert_eq!(allowed["decision"], "no_objection", "{allowed}");
    let listed = pool.listed();
    let held = &listed["worktrees"][0]["held"];
    assert!(
        held["session"].as_str().unwrap().ends_with("/sess-123"),
        "the hook's session holds it now: {listed}"
    );
    assert_eq!(held["agent"], serde_json::Value::Null);
    assert_eq!(pool.steps(), ["prepare worktree1"], "taken again as it is");

    let ended = Pool::decided(&pool.hook(&pool.checkout, "session-ended", serde_json::json!({})));
    assert_eq!(ended["decision"], "no_objection", "{ended}");
    let listed = pool.listed();
    assert_eq!(
        listed["worktrees"][0]["held"],
        serde_json::Value::Null,
        "{listed}"
    );
    assert_eq!(listed["worktrees"][0]["record"], serde_json::Value::Null);
}

#[test]
fn an_agents_end_lets_go_of_its_worktree_and_another_agents_end_of_nothing() {
    let pool = Pool::new(1);
    let worktree = pool.take("agent-1");
    pool.release("worktree1");
    let by_agent = serde_json::json!({
        "agent": "b2",
        "thread": "subagent",
        "tool": {"kind": "shell", "command": "ls"}
    });
    Pool::decided(&pool.hook(&worktree, "before-tool", by_agent));
    let held = || pool.listed()["worktrees"][0]["held"].clone();
    assert_eq!(held()["agent"], "b2");
    Pool::decided(&pool.hook(&worktree, "agent-ended", serde_json::json!({"agent": "c3"})));
    assert_eq!(held()["agent"], "b2", "another agent held nothing");
    Pool::decided(&pool.hook(&worktree, "agent-ended", serde_json::json!({"agent": "b2"})));
    assert_eq!(held(), serde_json::Value::Null);
    assert!(worktree.exists(), "its directory stays");
}

#[test]
fn a_tool_take_is_an_agent_of_its_own_and_the_command_line_sees_and_releases_it() {
    let pool = Pool::new(3);
    let mut tools = Mcp::start(&pool.setup, "alice", &pool.checkout);

    let first = tools.tool(
        "yw_worktree_take",
        serde_json::json!({"purpose": "review the invoice change"}),
    );
    let first = first.ok().clone();
    assert_eq!(first["worktree"], "worktree1");
    assert_eq!(first["prepared"], true);
    assert_eq!(first["again"], false);
    assert_eq!(first["notes"], serde_json::json!([]));
    assert_eq!(
        canonical(Path::new(first["path"].as_str().unwrap())),
        pool.worktree("worktree1")
    );
    let agent = first["agent"].as_str().unwrap().to_owned();
    assert!(agent.starts_with("cli-"), "{agent}");

    let second = tools.tool(
        "yw_worktree_take",
        serde_json::json!({"purpose": "try the new index"}),
    );
    assert_eq!(second.ok()["worktree"], "worktree2");
    assert_ne!(second.ok()["agent"], first["agent"]);
    assert_eq!(second.ok()["session_id"], first["session_id"]);

    let listed = tools.tool("yw_worktrees", serde_json::json!({}));
    let listed = listed.ok();
    assert_eq!(listed["server"], true);
    assert_eq!(listed["worktrees"][0]["held"]["agent"], agent.as_str());
    assert_eq!(
        listed["worktrees"][0]["held"]["purpose"],
        "review the invoice change"
    );
    assert_eq!(listed["worktrees"][2]["held"], serde_json::Value::Null);
    assert_eq!(listed["worktrees"][2]["prepared"], false);
    assert_eq!(
        pool.listed()["worktrees"][1]["held"]["purpose"],
        "try the new index"
    );

    write(&pool.worktree("worktree1"), "notes.txt", "keep me\n");
    let released = tools.tool("yw_worktree_release", serde_json::json!({"agent": agent}));
    assert_eq!(released.ok()["released"]["worktree"], "worktree1");
    let by_name = tools.tool(
        "yw_worktree_release",
        serde_json::json!({"name": "worktree2"}),
    );
    assert_eq!(by_name.ok()["released"]["worktree"], "worktree2");
    let nothing = tools.tool(
        "yw_worktree_release",
        serde_json::json!({"name": "worktree2"}),
    );
    assert!(nothing.is_error, "{}", nothing.text);
    assert_eq!(
        pool.listed()["worktrees"][0]["held"],
        serde_json::Value::Null
    );

    let again = tools.tool(
        "yw_worktree_take",
        serde_json::json!({"purpose": "the next change"}),
    );
    let again = again.ok();
    assert_eq!(again["worktree"], "worktree1");
    assert_eq!(again["prepared"], false);
    let rescued = again["rescued"].as_str().unwrap();
    assert!(rescued.starts_with("yw/rescue/worktree1-"), "{rescued}");
    assert!(
        again["notes"][0].as_str().unwrap().contains(rescued),
        "{again}"
    );
    assert_eq!(
        git(&pool.checkout, &["show", &format!("{rescued}:notes.txt")]),
        "keep me\n"
    );
    assert_eq!(
        pool.steps()[..2],
        ["prepare worktree1", "prepare worktree2"]
    );
    assert_eq!(pool.steps()[2], "reset worktree1");
}

#[test]
fn the_worktree_tools_leave_a_pool_alone_whose_checkout_names_another_project_by_now() {
    let pool = Pool::new(1);
    let mut tools = Mcp::start(&pool.setup, "alice", &pool.checkout);
    tools.tool("yw_worktrees", serde_json::json!({})).ok();
    names_project(&pool.checkout, "globex");
    let refused = tools.tool("yw_worktree_take", serde_json::json!({"purpose": "x"}));
    let why = "a tool server that runs already has to be started again";
    assert!(refused.error().contains(why), "{}", refused.text);
    names_project(&pool.checkout, "acme");
    assert_eq!(
        pool.listed()["worktrees"][0]["held"],
        serde_json::Value::Null
    );
}

#[test]
fn a_tool_take_with_every_worktree_held_says_who_holds_them_and_waits_for_a_release() {
    let pool = Pool::new(1);
    let mut tools = Mcp::start(&pool.setup, "alice", &pool.checkout);
    let held = pool.take("agent-1");

    let busy = tools.tool("yw_worktree_take", serde_json::json!({"purpose": "x"}));
    assert!(
        busy.error().contains("worktree1 by the agent agent-1"),
        "{}",
        busy.text
    );
    let too_long = tools.tool(
        "yw_worktree_take",
        serde_json::json!({"purpose": "x", "wait_seconds": 841}),
    );
    assert!(
        too_long.error().contains("`wait_seconds`"),
        "{}",
        too_long.text
    );

    let started = Instant::now();
    let waited = std::thread::scope(|scope| {
        let waiting = scope.spawn(|| {
            tools.tool(
                "yw_worktree_take",
                serde_json::json!({"purpose": "x", "wait_seconds": 60}),
            )
        });
        std::thread::sleep(Duration::from_millis(1500));
        pool.release("worktree1");
        waiting.join().unwrap()
    });
    assert_eq!(
        canonical(Path::new(waited.ok()["path"].as_str().unwrap())),
        held
    );
    assert!(
        started.elapsed() < Duration::from_secs(30),
        "the wait ended with the release"
    );
    let listed = tools.tool("yw_worktrees", serde_json::json!({}));
    assert_eq!(
        listed.ok()["worktrees"][0]["held"]["agent"],
        waited.ok()["agent"]
    );
}

#[test]
fn the_tools_release_by_name_only_a_worktree_their_session_took() {
    let pool = Pool::new(2);
    let mut tools = Mcp::start(&pool.setup, "alice", &pool.checkout);
    pool.take("agent-1");
    let refused = tools.tool(
        "yw_worktree_release",
        serde_json::json!({"name": "worktree1"}),
    );
    let said = refused.error();
    assert!(
        said.contains("worktree1 is held by an agent of another session"),
        "{said}"
    );
    assert!(said.contains("yw worktree release worktree1"), "{said}");
    assert_eq!(
        pool.listed()["worktrees"][0]["held"]["agent"],
        "agent-1",
        "the other agent keeps its worktree"
    );

    let own = tools.tool("yw_worktree_take", serde_json::json!({"purpose": "x"}));
    assert_eq!(own.ok()["worktree"], "worktree2");
    // The pool is smaller by now, and the session still has what it took.
    fs::write(pool.settings_file(), pool_table(&pool.kit, 1)).unwrap();
    let released = tools.tool(
        "yw_worktree_release",
        serde_json::json!({"name": "worktree2"}),
    );
    assert_eq!(released.ok()["released"]["worktree"], "worktree2");
    pool.release("worktree1");
}

#[test]
fn the_worktree_tools_of_a_checkout_without_a_pool_and_a_malformed_release_are_tool_errors() {
    let setup = Setup::new();
    let api = setup.checkout("api", Some("api"), API_REMOTE);
    let mut tools = Mcp::start(&setup, "alice", &api);
    for (tool, arguments) in [
        ("yw_worktree_take", serde_json::json!({"purpose": "x"})),
        (
            "yw_worktree_release",
            serde_json::json!({"name": "worktree1"}),
        ),
        ("yw_worktrees", serde_json::json!({})),
    ] {
        let reply = tools.tool(tool, arguments);
        assert!(
            reply.error().contains("[worktrees]"),
            "{tool}: {}",
            reply.text
        );
    }

    let pool = Pool::new(2);
    let mut tools = Mcp::start(&pool.setup, "alice", &pool.checkout);
    for arguments in [
        serde_json::json!({}),
        serde_json::json!({"name": "worktree1", "agent": "agent-1"}),
        serde_json::json!({"name": "Worktree 1"}),
    ] {
        let reply = tools.tool("yw_worktree_release", arguments);
        assert!(reply.error().starts_with("`name`: "), "{}", reply.text);
    }
    let unknown = tools.tool(
        "yw_worktree_release",
        serde_json::json!({"name": "worktree9"}),
    );
    assert!(
        unknown.error().contains("worktree1, worktree2"),
        "{}",
        unknown.text
    );
}
