//! `yw doctor --reset-state`: what it clears, what it leaves, and who keeps it from clearing anything.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Output;

use serde_json::json;
use time::OffsetDateTime;
use yw_client::credentials::CredentialKey;
use yw_client::server_url::ServerUrl;
use yw_client::state::StateDir;
use yw_test_server::START;

use crate::support::{API_REMOTE, Setup, json, status, write};

const RUN: &str = "r-0123456789ab";

/// Alice in her checkout, which lends one worktree.
struct Desk {
    setup: Setup,
    checkout: PathBuf,
    state: StateDir,
}

impl Desk {
    fn new() -> Self {
        let setup = Setup::new();
        let checkout = setup.checkout("api", Some("api"), API_REMOTE);
        let pool = r#"[worktrees]
count = 1
base = "main"
prepare = 'git -C "$YW_CHECKOUT" worktree add -q --detach "$YW_WORKTREE_PATH" "$YW_WORKTREE_BASE"'
reset = "true"
"#;
        write(&checkout.join(".git/yw"), "worktrees.toml", pool);
        let key = CredentialKey {
            server: ServerUrl::parse(&setup.server.url()).unwrap(),
            project: "acme".parse().unwrap(),
        };
        let state = StateDir::new(&setup.home(&setup.alice).join("state"), &key);
        Self {
            setup,
            checkout,
            state,
        }
    }

    fn yw(&self, args: &[&str]) -> Output {
        let mut yw = self.setup.yw(&self.setup.alice, &self.checkout);
        yw.args(args).output().unwrap()
    }

    /// Every file yw keeps for alice, by its path from her directory of yw.
    fn files(&self) -> BTreeSet<String> {
        fn collect(dir: &Path, base: &Path, found: &mut BTreeSet<String>) {
            for entry in fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    collect(&path, base, found);
                } else {
                    let path = path.strip_prefix(base).unwrap();
                    found.insert(path.display().to_string());
                }
            }
        }
        let home = self.setup.home(&self.setup.alice);
        let mut found = BTreeSet::new();
        collect(&home, &home, &mut found);
        found
    }
}

/// Whether the file at `path` holds what the server can be asked for again.
fn is_remembered(path: &str) -> bool {
    let of_the_server = path.starts_with("state/cache/") || path.starts_with("state/sessions/");
    let is_counted = ["/report.", "/edits."]
        .iter()
        .any(|name| path.contains(name));
    of_the_server && !is_counted && !path.ends_with(".lock")
}

#[test]
fn a_fresh_start_leaves_the_sign_in_the_runs_and_the_held_worktree() {
    let desk = Desk::new();
    let taken = desk.yw(&["worktree", "take", "--agent", "one"]);
    assert_eq!(status(&taken), 0);
    assert_eq!(status(&desk.yw(&["sync", "--force"])), 0);
    write(&desk.state.runs().join(RUN), "run.json", "{}");
    let before = desk.files();
    for part in ["/settings.json", "/sessions/", ".hold.json", RUN] {
        assert!(before.iter().any(|path| path.contains(part)), "{before:?}");
    }

    let unasked = desk.yw(&["doctor", "--reset-state", "--json"]);
    assert_eq!(json(&unasked)["error"]["code"], "not_a_terminal");
    assert_eq!(desk.files(), before);

    let out = desk.yw(&["doctor", "--reset-state", "--yes", "--json"]);
    assert_eq!(status(&out), 0);
    let answer = json(&out);
    assert_eq!(answer["project"], "acme");
    let left: BTreeSet<_> = before
        .into_iter()
        .filter(|path| !is_remembered(path))
        .collect();
    assert_eq!(desk.files(), left);

    let who = json(&desk.yw(&["whoami", "--json"]));
    assert_eq!(who["member"]["handle"], "alice");
    let released = desk.yw(&["worktree", "release", "worktree1"]);
    assert_eq!(status(&released), 0);
}

#[test]
fn nothing_is_cleared_while_a_listener_or_a_run_is_at_work() {
    let desk = Desk::new();
    assert_eq!(status(&desk.yw(&["sync", "--force"])), 0);
    let listens = desk.state.lock_file("run-listen-0a1b").unwrap();
    let run = desk.state.runs().join(RUN);
    write(&run, "run.json", "{}");
    for (lock, who) in [
        (listens, "yw run listen works in a checkout of this project"),
        (run.join("driver"), "the run r-0123456789ab works here"),
    ] {
        fs::write(&lock, "4711").unwrap();
        let held = fs::File::open(&lock).unwrap();
        held.lock().unwrap();
        let before = desk.files();
        let refused = desk.yw(&["doctor", "--reset-state", "--yes", "--json"]);
        assert_eq!(status(&refused), 1);
        let error = &json(&refused)["error"];
        assert_eq!(error["code"], "state_in_use");
        let why = error["message"].as_str().unwrap();
        assert!(why.contains(&format!("{who} (process 4711)")), "{why}");
        assert_eq!(desk.files(), before);
    }
}

#[test]
fn what_was_counted_for_the_reports_goes_on_from_where_it_was() {
    let desk = Desk::new();
    // The server takes the counts of the days around its own.
    desk.setup.server.advance(OffsetDateTime::now_utc() - START);
    let count = |session: &str| {
        let input = json!({
            "protocol": 1, "session": session, "cwd": desk.checkout, "thread": "main",
        });
        let mut hook = desk.setup.yw(&desk.setup.alice, &desk.checkout);
        hook.env("YW_OFF", "1");
        hook.args(["hook", "neutral", "session-started"]);
        let out = hook.write_stdin(input.to_string()).output().unwrap();
        assert_eq!(status(&out), 0);
    };
    let sent = || {
        assert_eq!(status(&desk.yw(&["sync", "--force"])), 0);
        let log = desk.setup.server.request_log();
        let newest = log.iter().rev().find_map(|request| {
            let (_, count) = request.split_once(r#""switched_off":"#)?;
            Some(
                count
                    .chars()
                    .take_while(char::is_ascii_digit)
                    .collect::<String>(),
            )
        });
        newest.unwrap()
    };

    count("sess-1111-aaaa");
    assert_eq!(sent(), "1");
    count("sess-2222-bbbb");
    assert_eq!(status(&desk.yw(&["doctor", "--reset-state", "--yes"])), 0);
    count("sess-3333-cccc");
    assert_eq!(sent(), "3", "the server keeps the newest count of a day");
}
