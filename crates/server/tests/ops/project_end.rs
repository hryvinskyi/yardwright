//! What the operator does with a project on the server's own command line, on the database file: how it
//! looks, its deletion with a time to take it back in, and its erasing.

use time::{Duration, OffsetDateTime};

use yw_app::ports::Store;
use yw_domain::project::{Ends, ProjectSlug};
use yw_store_sqlite::SqliteStore;

use crate::support::{Place, Ran, Server, init, request, run};

/// Runs `yw-server admin project` with these words on the database of `place`.
fn project(place: &Place, words: &[&str]) -> Ran {
    let args = [&["admin", "project"][..], words].concat();
    run(&place.database(), &args, &[])
}

/// Asserts that the command did what it was asked and said each of `parts`.
fn assert_said(ran: &Ran, parts: &[&str]) {
    assert_eq!(ran.code, Some(0), "{ran:?}");
    for part in parts {
        assert!(ran.stdout.contains(part), "'{part}' is not in: {ran:?}");
    }
}

/// Asserts that the command refused, and that its sentence holds each of `parts`.
fn assert_refused(ran: &Ran, parts: &[&str]) {
    assert_eq!(ran.code, Some(1), "{ran:?}");
    for part in parts {
        assert!(ran.stderr.contains(part), "'{part}' is not in: {ran:?}");
    }
}

/// The time of `widgets` in the database of `place`; `None` when the project is not there.
async fn ends(place: &Place) -> Option<Option<Ends>> {
    let store = SqliteStore::open(&place.database()).await.unwrap();
    let slug = ProjectSlug::parse("widgets").unwrap();
    let project = store.read().await.unwrap().project_by_slug(&slug).await;
    store.close().await;
    project.unwrap().map(|project| project.ends)
}

/// Sets the time of `widgets` to one that ran out an hour ago.
async fn let_its_time_run_out(place: &Place) {
    let store = SqliteStore::open(&place.database()).await.unwrap();
    let slug = ProjectSlug::parse("widgets").unwrap();
    let mut tx = Store::begin(&store).await.unwrap();
    let project = tx.project_by_slug(&slug).await.unwrap().unwrap();
    let ends = Ends {
        at: OffsetDateTime::now_utc() - Duration::HOUR,
        ..project.ends.unwrap()
    };
    tx.set_project_ends(project.id, Some(&ends)).await.unwrap();
    tx.commit().await.unwrap();
    store.close().await;
}

#[tokio::test]
async fn the_operator_deletes_a_project_with_a_week_to_take_it_back_and_at_once_only_after_that() {
    let place = Place::new();
    init(&place.database());
    let refused = project(&place, &["delete", "widgets", "--now"]);
    assert_refused(
        &refused,
        &[
            "'widgets' is in use",
            "yw-server admin project delete widgets",
        ],
    );
    assert_eq!(ends(&place).await, Some(None));

    let begun = project(&place, &["delete", "widgets"]);
    assert_said(
        &begun,
        &[
            "'widgets'",
            "1 person",
            "yw-server admin project keep widgets",
        ],
    );
    let asked = ends(&place).await.flatten().unwrap();
    let left = asked.at - OffsetDateTime::now_utc();
    assert!(
        left > Duration::days(6) && left <= Duration::days(7),
        "{left}"
    );
    let exported = place.path("widgets.yw");
    let export = ["export", "widgets", "--to", exported.to_str().unwrap()];
    assert_refused(
        &project(&place, &export),
        &["yw-server admin project keep widgets"],
    );

    let kept = project(&place, &["keep", "widgets"]);
    assert_said(&kept, &["'widgets'", "change it"]);
    assert_eq!(ends(&place).await, Some(None));

    project(&place, &["delete", "widgets"]);
    let erased = project(&place, &["delete", "widgets", "--now"]);
    assert_said(&erased, &["'widgets'", "snapshot"]);
    assert_eq!(ends(&place).await, None);
    init(&place.database());
}

#[tokio::test]
async fn a_project_whose_time_ran_out_is_kept_on_the_file_before_a_server_starts_on_it_or_erased() {
    let place = Place::new();
    let alice = init(&place.database());
    project(&place, &["delete", "widgets"]);
    let_its_time_run_out(&place).await;
    let kept = project(&place, &["keep", "widgets"]);
    assert_said(&kept, &["'widgets'"]);
    let mut server = Server::spawn(&place.database(), &[]);
    let (status, _) = request(server.address, "GET", "/v1/me", &alice, None);
    assert_eq!(status, 200);
    drop(server);

    project(&place, &["delete", "widgets"]);
    let_its_time_run_out(&place).await;
    server = Server::spawn(&place.database(), &[]);
    let wait = std::time::Duration::from_secs(20);
    server.log("a project whose time ran out was erased", wait);
    drop(server);
    assert_eq!(ends(&place).await, None);
}

#[tokio::test]
async fn a_project_whose_time_ran_out_is_said_to_be_open_to_nobody_until_it_is_kept() {
    let place = Place::new();
    init(&place.database());
    let file = place.path("widgets.yw");
    let export = ["export", "widgets", "--to", file.to_str().unwrap()];
    assert_said(&project(&place, &export), &["another file"]);
    project(&place, &["delete", "widgets"]);
    let_its_time_run_out(&place).await;
    for asked in [["reopen", "widgets"], ["delete", "widgets"]] {
        assert_said(
            &project(&place, &asked),
            &[
                "Its time ran out",
                "nobody can open it",
                "yw-server admin project keep widgets",
            ],
        );
    }
}

#[test]
fn the_operator_gives_a_project_a_name_and_a_colour_and_changes_one_without_the_other() {
    let place = Place::new();
    init(&place.database());
    let named = project(&place, &["set", "widgets", "--name", "Widgets shop"]);
    assert_said(&named, &["'widgets'", "Widgets shop", "gray"]);
    let coloured = project(&place, &["set", "widgets", "--colour", "teal"]);
    assert_said(&coloured, &["Widgets shop", "teal"]);
    let unnamed = project(&place, &["set", "widgets", "--name", ""]);
    assert_said(&unnamed, &["no name of its own", "teal"]);
    let nothing = project(&place, &["set", "widgets"]);
    assert_eq!(nothing.code, Some(2), "{nothing:?}");
}
