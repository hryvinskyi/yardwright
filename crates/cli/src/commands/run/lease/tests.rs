use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use yw_client::ClientOptions;
use yw_client::api::{NewItem, ReleaseWorktreeRequest, WorktreeRelease};
use yw_domain::item::Title;
use yw_domain::worktree::WorktreeName;
use yw_run::RunKey;
use yw_test_server::TestServer;

use super::lease::Lease;
use crate::commands::worktree::{beats::Beats, machine, pool::Pool};
use crate::context::Context;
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

#[test]
fn a_run_reuses_its_prepared_pool_lease_and_cannot_release_a_replacement_holder() {
    let root = tempfile::tempdir().unwrap();
    let checkout = root.path().join("checkout");
    fs::create_dir(&checkout).unwrap();
    git(&checkout, &["init", "-qb", "main"]);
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
    let server = TestServer::start().unwrap();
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
                root.path().join("config").display().to_string(),
            ),
            (
                "YW_STATE_DIR".to_owned(),
                root.path().join("state").display().to_string(),
            ),
            ("YW_TOKEN".to_owned(), alice.token),
        ]
        .into(),
        checkout.clone(),
        Printer::new(false, false),
        ClientOptions::default(),
    );
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            let connection = ctx.connect().await.unwrap();
            let first = connection
                .register("run", "first", false)
                .await
                .unwrap()
                .session_id;
            let second = connection
                .register("run", "second", false)
                .await
                .unwrap()
                .session_id;
            let item = connection
                .client
                .create_item(&NewItem::new(None, Title::parse("Refunds").unwrap()))
                .await
                .unwrap()
                .item
                .id;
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
            git(
                &checkout,
                &[
                    "worktree",
                    "add",
                    "-q",
                    "--detach",
                    expected.to_str().unwrap(),
                    "main",
                ],
            );
            pool.mark_prepared(&name).unwrap();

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
            let watch = again.watch(&connection, &ctx, stop.clone()).unwrap();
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
            }
            .send(time::OffsetDateTime::now_utc())
            .await
            .unwrap();
            assert_eq!(
                synced.beats, 0,
                "ordinary sync cannot retake a lost run lease"
            );
            let lost = again.watch(&connection, &ctx, stop.clone()).unwrap();
            let deadline = Instant::now() + Duration::from_secs(5);
            while !stop.load(Ordering::Acquire) && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(10));
            }
            assert!(
                stop.load(Ordering::Acquire),
                "the watcher stops work after lease loss"
            );
            drop(lost);
            pool.files()
                .mark_free(&name, time::OffsetDateTime::now_utc())
                .unwrap();
            let replacement = take(second, &second_key).await.unwrap();
            assert!(again.confirm(&connection, &ctx).await.is_err());
            again.release(&connection, &ctx).await.unwrap();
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
                tokio::join!(replacement.release(&connection, &ctx), while_locked);
            while_locked.unwrap();
            assert!(
                released.is_err(),
                "the release was applied but its response was lost"
            );
            replacement.release(&connection, &ctx).await.unwrap();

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
            after_recovery.release(&connection, &ctx).await.unwrap();
            assert!(
                expected.join(".git").exists(),
                "a released pool tree stays registered"
            );
        });
}
