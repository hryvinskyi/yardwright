//! Which pictures are sent, which are given up, and which are tried again.

use std::fs;
use std::path::Path;
use std::time::Duration;

use yw_client::private_file::Principal;
use yw_domain::commit::CommitSha;
use yw_domain::run::story::Story;
use yw_domain::run::view::{After, Picture, PngSize, ShownView, ViewName};
use yw_fake_endpoints::{FakeHttp, HttpAnswer};
use yw_run::RunKey;

use super::super::changes::tests::client_of;
use super::super::content::news;
use super::*;
use crate::commands::run::journal::ReportFate;
use crate::commands::run::journal::record::Record;
use crate::commands::run::journal::record::tests::{attempt, found};
use crate::commands::run::sample::record;

/// What a picture is known by that holds `content`.
pub(in super::super) fn known_by(content: &str) -> PictureDigest {
    let digest = Sha256::digest(content);
    let digits: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    PictureDigest::parse(&digits).unwrap()
}

fn picture(content: &str) -> Picture {
    let size = PngSize {
        width: 1,
        height: 1,
    };
    let commit = CommitSha::parse(&"b".repeat(40)).unwrap();
    let bytes = u64::try_from(content.len()).unwrap();
    Picture::new(known_by(content), size, bytes, commit).unwrap()
}

/// `record` with a published story that shows the view `cart`, before the work and after it.
pub(in super::super) fn showing(mut record: Record, before: &str, after: &str) -> Record {
    let mut attempt = attempt("Bills were a cent off.", found());
    let name = ViewName::parse("cart").unwrap();
    let after = After::Picture(picture(after));
    let view = ShownView::new(name, "", Some(picture(before)), after);
    let story = attempt.target.story.take().unwrap();
    attempt.target.story = Some(Story::with_views(story, vec![view], ""));
    record.publication = Some(attempt);
    record
}

/// Writes down the picture of the view `cart` on `side`.
pub(in super::super) fn write_picture(journal: &Journal, side: &str, content: &str) {
    let folder = journal.records().with_file_name("views");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join(format!("cart-{side}.png")), content).unwrap();
}

pub(in super::super) fn journal_in(dir: &Path) -> Journal {
    let key = RunKey::parse("r-0123456789ab").unwrap();
    Journal::of(dir, &key, Principal::from_env(&|_| None))
}

/// The report of `record` that the server took, after which it waits for the pictures `wanted`.
pub(in super::super) fn taken(record: &Record, wanted: &[&str]) -> LastReport {
    LastReport {
        fate: ReportFate::Taken,
        wanted: wanted.iter().map(|content| known_by(content)).collect(),
        ..news(None, record, None, &[]).unwrap()
    }
}

fn at_work() -> watch::Receiver<Option<Instant>> {
    let (leave, leaving) = watch::channel(None);
    // The work goes on for as long as the test does.
    std::mem::forget(leave);
    leaving
}

fn over() -> watch::Receiver<Option<Instant>> {
    watch::channel(Some(Instant::now() + Duration::from_secs(9))).1
}

fn refused(status: u16, code: &str) -> HttpAnswer {
    let body = serde_json::json!({"error": {"code": code, "message": "No."}});
    HttpAnswer::new(status, &body.to_string())
}

#[tokio::test]
async fn a_picture_is_wanted_until_the_server_took_it_or_refused_it_for_good() {
    // Of each answer to the first picture: which are still wanted, and whether it is tried again.
    let cases: [(HttpAnswer, &[&str], bool); 3] = [
        (HttpAnswer::new(204, ""), &["after"], false),
        (refused(409, "picture_not_named"), &["after"], false),
        (refused(503, "too_many_uploads"), &["before", "after"], true),
    ];
    for (answer, left, is_put_off) in cases {
        let dir = tempfile::tempdir().unwrap();
        let journal = journal_in(dir.path());
        write_picture(&journal, "before", "before");
        write_picture(&journal, "after", "after");
        let mut last = taken(
            &showing(record(vec![], true), "before", "after"),
            &["before", "after"],
        );
        journal.write_report(&last).unwrap();
        let server = FakeHttp::start(answer.clone()).unwrap();
        let mut pictures = ToldPictures::new(client_of(&server));
        pictures
            .tell(&journal, &mut last, &at_work(), || {
                panic!("the work goes on")
            })
            .await;

        let requests = server.requests();
        let [sent] = requests.as_slice() else {
            panic!("one at a time: {requests:?}");
        };
        let route = format!("/v1/runs/r-0123456789ab/pictures/{}", known_by("before"));
        assert_eq!((&sent.path, &sent.body[..]), (&route, &b"before"[..]));
        let expected: Vec<_> = left.iter().map(|content| known_by(content)).collect();
        assert_eq!(last.wanted, expected, "{answer:?}");
        assert_eq!(
            journal.last_report().unwrap(),
            last,
            "the next process knows it too"
        );
        assert_eq!(pictures.put_off().is_some(), is_put_off, "{answer:?}");
    }
}

#[tokio::test]
async fn what_kept_the_pictures_from_the_server_keeps_none_from_the_next_process() {
    // Of each answer that is not the server's word on a picture: how many of the two are tried.
    let cases = [
        // What stands before the server may take a smaller one.
        (HttpAnswer::new(413, "<html>"), 2),
        (refused(401, "unauthorized"), 1),
        (refused(426, "client_too_old"), 1),
        (refused(405, "method_not_allowed"), 1),
    ];
    for (answer, tried) in cases {
        let dir = tempfile::tempdir().unwrap();
        let journal = journal_in(dir.path());
        write_picture(&journal, "before", "before");
        write_picture(&journal, "after", "after");
        let story = showing(record(vec![], true), "before", "after");
        let mut last = taken(&story, &["before", "after"]);
        journal.write_report(&last).unwrap();
        for (answer, tried, left) in [
            (answer.clone(), tried, &["before", "after"][..]),
            (HttpAnswer::new(204, ""), 2, &[]),
        ] {
            let server = FakeHttp::start(answer.clone()).unwrap();
            let mut pictures = ToldPictures::new(client_of(&server));
            while pictures.tell(&journal, &mut last, &over(), || {}).await != Told::All {}
            assert_eq!(server.requests().len(), tried, "{answer:?}");
            let left: Vec<_> = left.iter().map(|content| known_by(content)).collect();
            assert_eq!(last.wanted, left, "{answer:?}");
            assert_eq!(journal.last_report().unwrap(), last);
        }
        let log = journal.log().unwrap();
        assert_eq!(log.matches("pictures_unsupported").count(), 1, "{log}");
    }
}

#[tokio::test]
async fn a_picture_whose_bytes_are_not_here_any_more_is_given_up() {
    let dir = tempfile::tempdir().unwrap();
    let journal = journal_in(dir.path());
    // Another picture took the place of the one before the work, and the other file is gone.
    write_picture(&journal, "before", "later");
    let story = showing(record(vec![], true), "before", "after");
    let mut last = taken(&story, &["before", "after", "of no view"]);
    let server = FakeHttp::start(HttpAnswer::new(204, "")).unwrap();
    let mut pictures = ToldPictures::new(client_of(&server));
    let mut told = Told::Part;
    while told != Told::All {
        told = pictures.tell(&journal, &mut last, &at_work(), || {}).await;
    }
    assert_eq!(last.wanted, []);
    assert_eq!(server.requests(), []);
}

#[tokio::test]
async fn a_picture_waits_for_its_next_try_only_while_the_work_goes_on() {
    let dir = tempfile::tempdir().unwrap();
    let journal = journal_in(dir.path());
    write_picture(&journal, "before", "before");
    let story = showing(record(vec![], true), "before", "after");
    let mut last = taken(&story, &["before"]);
    let server = FakeHttp::start(refused(503, "too_many_uploads")).unwrap();
    let mut pictures = ToldPictures::new(client_of(&server));
    let mut said = 0;
    let (at_work, over) = (at_work(), over());
    // The first try fails, the second is too early, and the end of the work waits for no time.
    let tries = [
        (&at_work, Told::All, 1, 0),
        (&at_work, Told::All, 1, 0),
        (&over, Told::Unheard, 2, 1),
        (&over, Told::Unheard, 3, 1),
    ];
    for (leaving, expected, requests, times_said) in tries {
        let told = pictures
            .tell(&journal, &mut last, leaving, || said += 1)
            .await;
        assert_eq!(told, expected);
        assert_eq!(server.requests().len(), requests);
        assert_eq!(said, times_said, "it is said once, when the work is over");
    }
    assert_eq!(pictures.put_off(), None);
}
