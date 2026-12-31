use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use yw_client::ClientOptions;
use yw_client::api::{NewItem, ReleaseWorktreeRequest, WorktreeRelease};
use yw_code_graph::worktree_key;
use yw_domain::ids::{ItemId, SessionId};
use yw_domain::item::Title;
use yw_domain::worktree::WorktreeName;
use yw_run::RunKey;
use yw_run_local::Trees;
use yw_test_server::TestServer;

use super::lease::{Lease, UNHEARD_LIMIT};
use crate::commands::worktree::{beats::Beats, machine, pool::Pool};
use crate::context::{Connection, Context};
use crate::output::Printer;

fn git(path: &Path, args: &[&str]) {
    let output = Command::new("git")
        .arg("-C")
        .arg(path)
        .args(args)
        .output()
        .unwrap();
    assert!(output.status.success(), "git {args:?}: {output:?}");
}

/// A checkout in `root` that lends one worktree, not prepared yet, as the commands of alice see it.
fn lending(root: &Path, server: &TestServer) -> (PathBuf, Context) {
    let checkout = root.join("checkout");
    fs::create_dir(&checkout).unwrap();
    git(&checkout, &["init", "-qb", "main"]);
    git(&checkout, &["config", "maintenance.auto", "false"]);
    git(
        &checkout,
        &[
            "-c",
            "user.name=Alice",
            "-c",
            "user.email=alice@example.com",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "Base",
        ],
    );
    fs::create_dir_all(checkout.join(".git/yw")).unwrap();
    fs::write(checkout.join(".git/yw/worktrees.toml"),
        "[worktrees]\ncount = 1\nbase = 'main'\nprepare = 'touch prepared-by-run'\nreset = 'true'\n").unwrap();
    let alice = server.project("acme", "alice").unwrap();
    fs::write(
        checkout.join(".yw.toml"),
        format!("server = {:?}\nproject = 'acme'\n", server.url()),
    )
    .unwrap();
    let ctx = Context::new(
        [
            (
                "YW_CONFIG_DIR".to_owned(),
                root.join("config").display().to_string(),
            ),
            (
                "YW_STATE_DIR".to_owned(),
                root.join("state").display().to_string(),
            ),
            ("YW_TOKEN".to_owned(), alice.token),
        ]
        .into(),
        checkout.clone(),
        Printer::new(false, false),
        ClientOptions::default(),
    );
    (checkout, ctx)
}

/// Makes the worktree `name` of the `pool` as a preparation does.
fn prepare(pool: &Pool, name: &WorktreeName) {
    let path = pool.path(name);
    let path = path.to_str().unwrap();
    let args = ["worktree", "add", "-q", "--detach", path, "main"];
    git(pool.checkout().root(), &args);
    pool.mark_prepared(name).unwrap();
}

/// A session of a run by the name `label`.
async fn session(connection: &Connection, label: &str) -> SessionId {
    let session = connection.register("run", label, false).await.unwrap();
    session.session_id
}

async fn item(connection: &Connection) -> ItemId {
    let new = NewItem::new(None, Title::parse("Refunds").unwrap());
    connection.client.create_item(&new).await.unwrap().item.id
}

#[test]
fn a_run_reuses_its_prepared_pool_lease_and_cannot_release_a_replacement_holder() {
    let root = tempfile::tempdir().unwrap();
    let server = TestServer::start().unwrap();
    let (checkout, ctx) = lending(root.path(), &server);
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            let connection = ctx.connect().await.unwrap();
            let first = session(&connection, "first").await;
            let second = session(&connection, "second").await;
            let item = item(&connection).await;
            let first_key = RunKey::parse("r-first").unwrap();
            let second_key = RunKey::parse("r-second").unwrap();
            let take = |session, key| {
                Lease::take(
                    &connection,
                    &ctx,
                    &checkout,
                    session,
                    item,
                    key,
                    Instant::now() + Duration::from_secs(30),
                )
            };
            let missing = take(first, &first_key).await.unwrap_err();
            assert_eq!(missing.code, "worktree_unusable");
            assert_eq!(server.requests_to("/v1/worktrees/take"), 0);
            assert!(!checkout.join("prepared-by-run").exists());
            let locations = ctx.locations().unwrap();
            let (pool, _) =
                Pool::locate(connection.checkout.as_ref().unwrap(), locations.state_dir()).unwrap();
            let name = WorktreeName::parse("worktree1").unwrap();
            let expected = pool.path(&name);
            prepare(&pool, &name);

            let lease = take(first, &first_key).await.unwrap();
            assert_eq!(lease.path, expected);
            assert_eq!(
                take(second, &second_key).await.unwrap_err().code,
                "worktree_busy"
            );
            let again = take(first, &first_key).await.unwrap();
            assert_eq!(
                serde_json::to_value(&again).unwrap(),
                serde_json::to_value(&lease).unwrap()
            );
            again.confirm(&connection, &ctx).await.unwrap();
            let stop = Arc::new(AtomicBool::new(false));
            let journal = super::journal::Journal::of(
                root.path(),
                &first_key,
                yw_client::private_file::Principal::from_env(&|name| ctx.var(name)),
            );
            let _driver = journal.drive().unwrap().unwrap();
            let watch = again
                .watch(
                    &connection,
                    &ctx,
                    stop.clone(),
                    &journal,
                    true,
                    UNHEARD_LIMIT,
                )
                .unwrap();
            let deadline = Instant::now() + Duration::from_secs(5);
            while server.requests_to("/v1/worktrees/beat") == 0 && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(10));
            }
            assert!(
                server.requests_to("/v1/worktrees/beat") > 0,
                "a beat during blocked rounds"
            );
            drop(watch);
            assert!(!stop.load(Ordering::Acquire));
            assert!(journal.log().unwrap_or_default().is_empty());

            let expect_note = |stop: &AtomicBool, note: &str| {
                let deadline = Instant::now() + Duration::from_secs(20);
                while !journal.log().unwrap_or_default().contains(note) {
                    assert!(Instant::now() < deadline, "no {note}: {:?}", journal.log());
                    std::thread::sleep(Duration::from_millis(10));
                }
                assert!(!stop.load(Ordering::Acquire), "{note} stopped the run");
            };
            server.refuse_once("GET", "/v1/worktrees");
            let watch = again
                .watch(
                    &connection,
                    &ctx,
                    stop.clone(),
                    &journal,
                    true,
                    UNHEARD_LIMIT,
                )
                .unwrap();
            expect_note(&stop, "lease_unheard hold_lookup_failed");
            expect_note(&stop, "lease_heard");
            drop(watch);

            let expect_stop = |reason: &str| {
                let stop = Arc::new(AtomicBool::new(false));
                let watcher = again
                    .watch(
                        &connection,
                        &ctx,
                        stop.clone(),
                        &journal,
                        true,
                        Duration::ZERO,
                    )
                    .unwrap();
                let deadline = Instant::now() + Duration::from_secs(10);
                while !stop.load(Ordering::Acquire) && Instant::now() < deadline {
                    std::thread::sleep(Duration::from_millis(10));
                }
                drop(watcher);
                assert!(stop.load(Ordering::Acquire), "expected stop for {reason}");
                let log = journal.log().unwrap();
                assert!(
                    log.lines()
                        .last()
                        .unwrap()
                        .ends_with(&format!("stop_lease {reason}")),
                    "{log}"
                );
            };
            server.refuse_once("GET", "/v1/worktrees");
            expect_stop("hold_lookup_failed");
            server.refuse_once("POST", "/v1/worktrees/beat");
            expect_stop("heartbeat_request_failed");
            server.delay_answers(Duration::from_secs(8));
            expect_stop("heartbeat_timeout");
            server.delay_answers(Duration::ZERO);
            assert!(!journal.log().unwrap().contains("remote_hold_missing"));

            connection
                .client
                .release_worktree(&ReleaseWorktreeRequest {
                    session_id: first,
                    machine: machine(&locations).unwrap(),
                    pool: pool.id().clone(),
                    release: WorktreeRelease::Holder {
                        holder_session: first,
                        agent: None,
                    },
                })
                .await
                .unwrap();
            let machine_id = machine(&locations).unwrap();
            let synced = Beats {
                client: &connection.client,
                state: pool.state(),
                sender: first,
                machine: &machine_id,
                state_base: locations.state_dir(),
                tell: &|text| panic!("{text}"),
            }
            .send(time::OffsetDateTime::now_utc())
            .await
            .unwrap();
            assert_eq!(
                synced.beats, 0,
                "ordinary sync cannot retake a lost run lease"
            );
            expect_stop("remote_hold_missing");
            assert_eq!(journal.log().unwrap().matches("stop_lease").count(), 4);
            pool.files()
                .mark_free(&name, time::OffsetDateTime::now_utc())
                .unwrap();
            let replacement = take(second, &second_key).await.unwrap();
            let trees = Trees::new(&checkout, &checkout.with_file_name("runs"));
            assert!(again.confirm(&connection, &ctx).await.is_err());
            again.release(&connection, &trees, &ctx).await.unwrap();
            replacement.confirm(&connection, &ctx).await.unwrap();
            server.refuse_response_once("POST", "/v1/worktrees/release");
            let lock = pool.lock(&name, Duration::ZERO).await.unwrap().unwrap();
            let while_locked = async {
                tokio::time::sleep(Duration::from_millis(100)).await;
                let result = replacement.confirm(&connection, &ctx).await;
                drop(lock);
                result
            };
            let (released, while_locked) =
                tokio::join!(replacement.release(&connection, &trees, &ctx), while_locked);
            while_locked.unwrap();
            assert!(
                released.is_err(),
                "the release was applied but its response was lost"
            );
            let learned = locations.state_dir().join("code");
            let learned = learned.join(worktree_key(&expected).unwrap());
            fs::create_dir_all(learned.join("0".repeat(64))).unwrap();
            replacement
                .release(&connection, &trees, &ctx)
                .await
                .unwrap();
            let left = fs::read_dir(&learned).unwrap().count();
            assert_eq!(left, 0, "nothing learned of the code outlives the run");

            server.refuse_response_once("POST", "/v1/worktrees/take");
            assert!(take(first, &first_key).await.is_err());
            assert!(
                Lease::release_unrecorded(&connection, &ctx, &checkout, first, item, &second_key)
                    .await
                    .is_err(),
                "a session alone does not identify this run's hold"
            );
            Lease::release_unrecorded(&connection, &ctx, &checkout, first, item, &first_key)
                .await
                .unwrap();
            let after_recovery = take(second, &second_key).await.unwrap();
            let stop = Arc::new(AtomicBool::new(false));
            server.stop();
            let watch = after_recovery
                .watch(
                    &connection,
                    &ctx,
                    stop.clone(),
                    &journal,
                    true,
                    UNHEARD_LIMIT,
                )
                .unwrap();
            expect_note(&stop, "lease_unheard heartbeat_network");
            drop(watch);
            assert!(
                expected.join(".git").exists(),
                "a released pool tree stays registered"
            );
        });
}

#[test]
fn a_run_that_took_a_worktree_while_the_pool_changed_works_in_the_pool_there_is_by_then() {
    let moved = "count = 1\nroot = '../elsewhere'";
    for (change, ended, there) in [
        (moved, "exit 7", "worktree1"),
        (moved, "exit 0", "worktree1"),
        ("count = 2", "exit 7", "worktree2"),
    ] {
        let root = tempfile::tempdir().unwrap();
        let server = TestServer::start().unwrap();
        let (checkout, ctx) = lending(root.path(), &server);
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let connection = ctx.connect().await.unwrap();
                let session = session(&connection, "first").await;
                let item = item(&connection).await;
                let locations = ctx.locations().unwrap();
                let here = connection.checkout.as_ref().unwrap();
                let (pool, _) = Pool::locate(here, locations.state_dir()).unwrap();
                prepare(&pool, &WorktreeName::parse("worktree1").unwrap());

                let file = checkout.join(".git/yw/worktrees.toml");
                let table = fs::read_to_string(&file).unwrap();
                let changed = table.replace("count = 1", change);
                fs::write(&file, &changed).unwrap();
                let there = WorktreeName::parse(there).unwrap();
                let by_then = pool.reread().unwrap();
                prepare(&by_then, &there);
                fs::write(checkout.join("changed.toml"), &changed).unwrap();
                let reset = format!("'mv changed.toml .git/yw/worktrees.toml; {ended}'");
                fs::write(&file, table.replace("'true'", &reset)).unwrap();

                let key = RunKey::parse("r-first").unwrap();
                let deadline = Instant::now() + Duration::from_secs(30);
                let taken =
                    Lease::take(&connection, &ctx, &checkout, session, item, &key, deadline);
                let lease = taken.await.unwrap();
                assert_eq!(lease.path, by_then.path(&there));
                lease.confirm(&connection, &ctx).await.unwrap();
                let machine = machine(&locations).unwrap();
                let held = connection.client.worktrees(Some(&machine)).await.unwrap();
                let holds: Vec<_> = held.pools.iter().flat_map(|pool| &pool.holds).collect();
                assert_eq!(holds.len(), 1, "{holds:?}");
            });
    }
}
