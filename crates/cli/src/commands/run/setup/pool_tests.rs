use std::collections::HashMap;
use std::fs::{self, File, TryLockError};
use std::path::Path;
use std::process::Command;
use std::time::Duration;

use serde_json::{Value, json};
use yw_client::ClientOptions;
use yw_client::worktree_pool::pool_id;
use yw_domain::worktree::settings::{PoolClosed, PoolFault, PoolField, StandingPool};

use super::*;
use crate::context::Context;
use crate::output::Printer;

/// A checkout that lends no worktrees, in a directory of its own.
struct Checkout {
    dir: tempfile::TempDir,
    setups: Setups,
}

impl Checkout {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("widgets");
        fs::create_dir(&root).unwrap();
        git(&root, &["init", "-q"]);
        // Git's own maintenance can take away the directory a worktree is being added to.
        git(&root, &["config", "maintenance.auto", "false"]);
        let names = "server = \"https://yw.example.com\"\nproject = \"widgets\"\n";
        fs::write(root.join(".yw.toml"), names).unwrap();
        let printer = Printer::new(false, false);
        let ctx = Context::new(HashMap::new(), root, printer, ClientOptions::default());
        let setups = Setups::here(&ctx).unwrap();
        Self { dir, setups }
    }

    fn file(&self) -> PathBuf {
        self.dir.path().join("widgets/.git/yw/worktrees.toml")
    }

    /// What the listener knows, where the server said this.
    fn beside(&self, server: Option<ServerSays>) -> Beside {
        Beside {
            lender: Lender {
                checkout: self.dir.path().join("widgets"),
                state: self.dir.path().join("state"),
            },
            is_preparing: false,
            server,
        }
    }

    fn stands(&self) -> StandingPool {
        stands(self.setups.pool(&self.beside(None)).answer)
    }

    /// The ask for a pool with its worktrees in the directory `root`.
    fn ask(&self, key: &str, root: &str) -> PoolAsk {
        let mut wanted = one_worktree();
        wanted["root"] = json!(root);
        self.ask_for(key, wanted)
    }

    fn ask_for(&self, key: &str, wanted: Value) -> PoolAsk {
        PoolAsk {
            key: key.parse().unwrap(),
            seen: self.stands().digest,
            wanted: serde_json::from_value(wanted).unwrap(),
            despite: BTreeSet::new(),
        }
    }

    /// What comes of an `ask` where nobody holds a worktree and no run is at work.
    fn changes(&self, ask: &PoolAsk) -> Told<PoolDone> {
        let nobody = self.pool().map(|pool| ServerSays {
            of: pool.project(),
            pool: pool.id().clone(),
            holders: Ok(BTreeMap::new()),
        });
        let beside = self.beside(nobody);
        self.setups.change_pool(ask, &beside, OpenRuns::default)
    }

    fn pool(&self) -> Option<Pool> {
        self.beside(None).lender.pool().unwrap()
    }

    /// Makes the first worktree of the pool as a project's own command does, and marks it prepared.
    fn makes_one_ready(&self) {
        let root = self.dir.path().join("widgets");
        let alice = [
            "-c",
            "user.name=alice",
            "-c",
            "user.email=alice@example.com",
        ];
        let commit = ["commit", "-q", "--allow-empty", "-m", "first"];
        git(&root, &[&alice[..], &commit].concat());
        git(
            &root,
            &["worktree", "add", "-q", "--detach", "../pool/worktree1"],
        );
        let pool = self.pool().unwrap();
        pool.mark_prepared(&pool.names()[0]).unwrap();
    }
}

/// Has the first worktree of `pool` as a process that prepares, resets or stops it does.
async fn at_the_first(pool: &Pool) -> File {
    let lock = pool.lock(&pool.names()[0], Duration::ZERO).await;
    lock.unwrap().unwrap()
}

/// The fields of a pool that has one.
fn one_worktree() -> Value {
    json!({
        "count": 1, "prepare": "true", "reset": "true", "idle": null, "idle_after": null,
        "root": "../pool", "prefix": null, "base": null,
    })
}

fn git(root: &Path, args: &[&str]) {
    let done = Command::new("git").arg("-C").arg(root).args(args).status();
    assert!(done.unwrap().success(), "{args:?}");
}

fn stands(answer: PoolAnswer) -> StandingPool {
    match answer {
        PoolAnswer::Stands(standing) => *standing,
        PoolAnswer::Closed(PoolClosed::Unusable) => panic!("the pool cannot be read"),
        PoolAnswer::Refused(refusal) => panic!("{refusal:?}"),
    }
}

/// Whether some process has the turn at the settings beside `file` now.
fn is_taken(file: &Path) -> bool {
    let lock = File::options()
        .write(true)
        .open(file.with_file_name("run.toml.lock"));
    lock.is_ok_and(|lock| matches!(lock.try_lock(), Err(TryLockError::WouldBlock)))
}

#[test]
fn a_pool_is_made_where_yw_keeps_nothing_yet_during_a_turn_in_which_no_run_can_begin() {
    let checkout = Checkout::new();
    let file = checkout.file();
    assert!(!file.parent().unwrap().exists());
    let mut looked = false;
    let ask = checkout.ask("change-1", "../pool");
    let done = checkout
        .setups
        .change_pool(&ask, &checkout.beside(None), || {
            looked = is_taken(&file);
            OpenRuns::default()
        });
    let made = stands(done.answer.answer);
    assert!(
        looked,
        "the runs in the way were looked for outside the turn"
    );
    assert_eq!(made.made, [ask.key]);
    assert_eq!(checkout.stands().says, made.says);
    assert!(done.answer.prepares);
    let worktrees = made.worktrees.unwrap();
    assert!(!worktrees.preparing, "nobody has begun to");
}

#[test]
fn a_pool_moves_only_once_the_server_said_who_holds_the_worktrees_of_that_pool() {
    let checkout = Checkout::new();
    let make = checkout.ask("change-1", "../pool");
    let beside = checkout.beside(None);
    let made = checkout
        .setups
        .change_pool(&make, &beside, OpenRuns::default);
    stands(made.answer.answer);
    let before = fs::read_to_string(checkout.file()).unwrap();
    let ask = checkout.ask("change-2", "../elsewhere");
    let project = checkout.pool().unwrap().project();
    let holders = |root: &str| ServerSays {
        of: project.clone(),
        pool: pool_id(&checkout.dir.path().join(root)).unwrap(),
        holders: Ok(BTreeMap::new()),
    };
    // The listener speaks for the project that the checkout named when it began.
    let mut before_another = holders("pool");
    before_another.of.project = "gadgets".parse().unwrap();
    for (server, why) in [
        (None, "It was changed while"),
        (Some(holders("other")), "It was changed while"),
        (Some(before_another), "yw run listen again"),
    ] {
        let beside = checkout.beside(server);
        let done = checkout
            .setups
            .change_pool(&ask, &beside, OpenRuns::default);
        let refused = PoolAnswer::Refused(PoolRefusal::NotWritten);
        assert_eq!(done.answer.answer, refused);
        let news = done.news.unwrap();
        assert!(news.contains(why), "{news}");
        assert_eq!(fs::read_to_string(checkout.file()).unwrap(), before);
    }
    let beside = checkout.beside(Some(holders("pool")));
    let done = checkout
        .setups
        .change_pool(&ask, &beside, OpenRuns::default);
    // No worktree was ever made in the first directory, so none is left there.
    assert_eq!(stands(done.answer.answer).left_in, None);
    assert!(done.answer.prepares);
}

#[test]
fn a_worktree_that_is_not_ready_is_tried_again_once_the_pool_makes_one_ready_in_another_way() {
    let checkout = Checkout::new();
    let beside = checkout.beside(None);
    let mut wanted = one_worktree();
    let mut prepares = |key: &str, field: &str, says: &str| {
        wanted[field] = json!(says);
        let ask = checkout.ask_for(key, wanted.clone());
        let done = checkout
            .setups
            .change_pool(&ask, &beside, OpenRuns::default);
        assert_eq!(stands(done.answer.answer).made.last(), Some(&ask.key));
        done.answer.prepares
    };
    assert!(prepares("change-1", "reset", "git status"), "it is new");
    assert!(prepares("change-2", "prepare", "./prepare"));
    assert!(prepares("change-3", "base", "main"));
    assert!(prepares("change-4", "reset", "./reset"));
    assert!(!prepares("change-5", "idle", "./stop"));

    checkout.makes_one_ready();
    assert!(!prepares("change-6", "prepare", "true"), "all are ready");
}

#[test]
fn a_pool_is_not_made_in_a_directory_that_is_in_none() {
    let checkout = Checkout::new();
    let done = checkout.changes(&checkout.ask("change-1", "../nowhere/pool"));
    let refused = PoolField::Root.refused(PoolFault::NoParent);
    let refused = PoolAnswer::Refused(PoolRefusal::Field(refused));
    assert_eq!(done.answer.answer, refused);
    assert!(!checkout.file().exists());
}

#[tokio::test]
async fn the_directory_of_a_worktree_that_is_only_being_made_is_told_as_left() {
    let checkout = Checkout::new();
    stands(
        checkout
            .changes(&checkout.ask("change-1", "../pool"))
            .answer
            .answer,
    );
    let pool = checkout.pool().unwrap();
    let _at_it = at_the_first(&pool).await;
    let moved = checkout.changes(&checkout.ask("change-2", "../elsewhere"));
    let left_in = stands(moved.answer.answer).left_in;
    assert_eq!(left_in, Some(pool.settings().root.display().to_string()));
}

#[tokio::test]
async fn worktrees_are_in_the_making_while_somebody_is_at_one_that_is_not_ready() {
    let checkout = Checkout::new();
    stands(
        checkout
            .changes(&checkout.ask("change-1", "../pool"))
            .answer
            .answer,
    );
    let counted = || {
        let worktrees = checkout.stands().worktrees.unwrap();
        (worktrees.ready, worktrees.preparing)
    };
    assert_eq!(counted(), (0, false));
    let _at_it = at_the_first(&checkout.pool().unwrap()).await;
    assert_eq!(counted(), (0, true));
    checkout.makes_one_ready();
    assert_eq!(counted(), (1, false));
}

#[test]
fn a_file_that_cannot_be_changed_alone_is_named_in_the_terminal() {
    let checkout = Checkout::new();
    stands(
        checkout
            .changes(&checkout.ask("change-1", "../pool"))
            .answer
            .answer,
    );
    let mixed = fs::read_to_string(checkout.file()).unwrap();
    fs::write(checkout.file(), mixed.replacen('\n', "\r\n", 1)).unwrap();
    let mut wanted = one_worktree();
    wanted["idle"] = json!("./stop");
    let done = checkout.changes(&checkout.ask_for("change-2", wanted));
    let news = done.news.unwrap();
    assert!(news.contains(" worktrees.toml ends some"), "{news}");
}
