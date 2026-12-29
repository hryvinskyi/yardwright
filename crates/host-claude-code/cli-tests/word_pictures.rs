//! The pictures that go with what a run's person says: the agents get both together, or neither.

use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::PathBuf;
use std::process::Child;
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use yw_domain::item::{FileKind, FileName, SendingKey};
use yw_domain::run::step::{RunStepBody, StepText};
use yw_domain::run::words::{WordPicture, WordPictures};
use yw_test_server::Browser;

use super::super::publication::says_instead;
use super::super::{Lab, text, tree};
use super::told_again::{prompt, resume};
use super::{key_of_the_run, wait_until_there, waiting, watched};

/// A picture as far as its first bytes tell, and no text.
const SHOT: &[u8] = b"\x89PNG\r\n\x1a\n\xff\0";

/// Where the run `key` asks for what was said to it.
fn words(key: &str) -> String {
    format!("/v1/runs/{key}/words")
}

/// Where it takes that from its person's hands.
fn take(key: &str) -> String {
    format!("/v1/runs/{key}/words/take")
}

/// Where it finds what `picture` holds.
fn bytes(key: &str, picture: &str) -> String {
    format!("/v1/runs/{key}/words/pictures/{picture}")
}

/// The folder of the copies on the run's machine.
fn copies(lab: &Lab, key: &str) -> PathBuf {
    lab.journal(key).with_file_name("word-pictures")
}

fn page(lab: &Lab) -> Browser {
    lab.server.browser(&lab.alice).unwrap()
}

/// Sends [`SHOT`] to the run `key` ahead of the words that name it.
fn send(page: &Browser, key: &str, picture: &str, name: &str) {
    let path = format!("/ui/api/runs/{key}/words/pictures/{picture}?name={name}");
    page.put_file(&path, SHOT).unwrap();
}

fn say(page: &Browser, key: &str, said: &Value) {
    page.put(&format!("/ui/api/runs/{key}/words"), said)
        .unwrap();
}

/// Another picture than [`SHOT`].
const OTHER: &[u8] = b"\x89PNG\r\n\x1a\n\xff\x01";

/// Puts a picture that holds `content` on the member's machine, and answers where.
fn picture_file(lab: &Lab, name: &str, content: &[u8]) -> String {
    let path = lab.root.path().join(name);
    fs::write(&path, content).unwrap();
    path.to_str().unwrap().to_owned()
}

/// What `yw run tell` with these arguments did, as it tells a program.
#[track_caller]
fn told(lab: &Lab, args: &[&str]) -> Value {
    let told = lab.yw(&[&["run", "tell", "--json"], args].concat());
    assert!(told.status.success(), "{}", text(&told.stderr));
    serde_json::from_slice(&told.stdout).unwrap()
}

/// What the agent at its `call`-th `piece` of work, `implement` or `review`, saw of `picture`.
fn seen(lab: &Lab, piece: &str, call: u32, picture: &str) -> Vec<u8> {
    fs::read(lab.bin.join(format!("{piece}-saw-{call}-{picture}.png"))).unwrap()
}

#[track_caller]
fn until(what: &str, is_so: impl Fn() -> bool) {
    let started = Instant::now();
    while !is_so() {
        assert!(started.elapsed() < Duration::from_secs(60), "never: {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// A run that waits for the check on its pull request, which ends with the test at the latest.
struct Waiting(Option<Child>);

impl Waiting {
    fn on(lab: &Lab, number: u32) -> (Self, String) {
        let item = lab.item(number, "Skip refunds of zero");
        let run = Self(Some(waiting(lab, &item)));
        (run, key_of_the_run(lab))
    }

    /// What the run printed once it ended by itself, and whether it did what it had to.
    fn ended(mut self) -> (bool, String) {
        let ended = self.0.take().unwrap().wait_with_output().unwrap();
        (ended.status.success(), text(&ended.stdout))
    }
}

impl Drop for Waiting {
    fn drop(&mut self) {
        if let Some(run) = &mut self.0 {
            let _ = run.kill();
            let _ = run.wait();
        }
    }
}

#[test]
fn both_agents_look_at_the_picture_also_when_the_run_is_cut_off_and_no_copy_outlives_the_run() {
    let lab = watched("describe = true", "");
    says_instead(
        &lab,
        "\"summary\":\"Skipped refunds of zero.\"",
        "\"summary\":\"Skipped, as '\"$picture\"' shows.\"",
    );
    fs::write(
        lab.bin.join("writes-2"),
        "fn refund() { skip_zero(); keep_button() }\n",
    )
    .unwrap();
    let (run, key) = Waiting::on(&lab, 101);
    fs::write(lab.bin.join("crash-review"), "").unwrap();
    let page = page(&lab);
    send(&page, &key, "p-1", "cart%20total.png");
    let said = json!({"key": "w-1", "text": "Put the total there.", "pictures": ["p-1"]});
    say(&page, &key, &said);
    wait_until_there(&lab.bin.join("review-prompt-2"));
    assert!(!run.ended().0, "its process was killed during the review");
    assert_eq!(seen(&lab, "implement", 2, "p-1"), SHOT);
    assert!(prompt(&lab, 2).contains("Put the total there."));
    assert_eq!(seen(&lab, "review", 2, "p-1"), SHOT);

    let copies = copies(&lab, &key);
    fs::set_permissions(&copies, fs::Permissions::from_mode(0o700)).unwrap();
    fs::remove_dir_all(&copies).unwrap();
    fs::remove_file(lab.bin.join("ci-slow")).unwrap();
    resume(&lab, &key);
    assert_eq!(seen(&lab, "review", 3, "p-1"), SHOT);
    for piece in ["implement", "review"] {
        let changed = lab.bin.join(format!("{piece}-changed"));
        assert!(!changed.exists(), "an agent could write into the copy");
    }
    assert!(!copies.exists());

    let body = fs::read_to_string(lab.bin.join("body")).unwrap();
    assert!(body.contains("Skipped, as p-1.png shows."), "{body}");
    assert!(!body.contains("word-pictures"), "{body}");
    let picture = WordPicture {
        key: SendingKey::parse("p-1").unwrap(),
        name: FileName::parse("cart total.png").unwrap(),
        kind: FileKind::Png,
        size: SHOT.len().try_into().unwrap(),
    };
    let told = RunStepBody::Told {
        text: StepText::of("Put the total there."),
        pictures: WordPictures::new(vec![picture]).unwrap(),
        wish: None,
    };
    let steps = lab.server.run_steps(&lab.alice, &key).unwrap();
    assert_eq!(steps.iter().filter(|step| step.body == told).count(), 1);
}

#[test]
fn words_whose_picture_cannot_be_copied_stay_their_persons_and_are_heard_with_it_later() {
    let lab = watched("", "");
    let (run, key) = Waiting::on(&lab, 102);
    let copies = copies(&lab, &key);
    fs::write(&copies, "in the way").unwrap();
    let page = page(&lab);
    send(&page, &key, "p-1", "cart.png");
    let said = json!({"key": "w-1", "text": "Put it there.", "pictures": ["p-1"]});
    say(&page, &key, &said);
    until("the run tried in two pauses", || {
        lab.server.requests_to(&bytes(&key, "p-1")) >= 2
    });
    assert_eq!(lab.server.requests_to(&take(&key)), 0);
    assert_eq!(lab.calls("implement"), 1);

    let instead = json!({"key": "w-2", "text": "Put the total there.", "instead_of": "w-1"});
    say(&page, &key, &instead);
    fs::remove_file(&copies).unwrap();
    wait_until_there(&lab.bin.join("implement-prompt-2"));
    let heard = prompt(&lab, 2);
    assert!(
        heard.contains("Put the total there.") && !heard.contains("Put it there."),
        "{heard}"
    );
    fs::remove_file(lab.bin.join("ci-slow")).unwrap();
    let (is_done, out) = run.ended();
    assert!(is_done, "{out}");
    assert_eq!(seen(&lab, "implement", 2, "p-1"), SHOT);
}

#[test]
fn a_run_that_waits_for_its_person_is_not_taken_up_without_a_picture_of_what_they_said() {
    let lab = watched("", "");
    let item = lab.item(103, "Skip refunds of zero");
    let key = Lab::key(&lab.yw(&["run", &item]));
    let page = page(&lab);
    for picture in ["p-1", "p-2"] {
        send(&page, &key, picture, "cart.png");
    }
    let said = json!({"key": "w-1", "text": "Put it there.", "pictures": ["p-1"]});
    say(&page, &key, &said);
    let refused = |code: &str| {
        let refused = lab.yw(&["run", "resume", &key, "--json"]);
        let why = text(&refused.stdout);
        assert!(!refused.status.success() && why.contains(code), "{why}");
        assert_eq!(lab.calls("implement"), 1);
        assert!(!tree(&lab, &key).exists());
    };
    let copies = copies(&lab, &key);
    fs::write(&copies, "in the way").unwrap();
    refused("\"run_word_pictures_unwritable\"");
    assert_eq!(lab.server.requests_to(&take(&key)), 0);
    fs::remove_file(&copies).unwrap();

    // They say something else once the run has looked, and the picture of that cannot be read.
    let instead = json!({
        "key": "w-2", "text": "Put the total there.", "pictures": ["p-2"], "instead_of": "w-1",
    });
    let meanwhile = key.clone();
    lab.server.meanwhile("GET", &words(&key), move || {
        say(&page, &meanwhile, &instead);
    });
    lab.server.refuse_once("GET", &bytes(&key, "p-2"));
    refused("\"run_word_pictures_unread\"");
    assert!(!copies.exists(), "it does not work on");

    resume(&lab, &key);
    let heard = prompt(&lab, 2);
    assert!(heard.contains("Put the total there."), "{heard}");
    assert_eq!(seen(&lab, "implement", 2, "p-2"), SHOT);
    assert!(!copies.exists());
}

#[test]
fn an_agent_hears_words_without_the_picture_that_the_server_has_no_more_and_is_told_which() {
    let lab = watched("", "");
    let item = lab.item(104, "Skip refunds of zero");
    let key = Lab::key(&lab.yw(&["run", &item]));
    let page = page(&lab);
    send(&page, &key, "p-1", "old.png");
    send(&page, &key, "p-2", "cart.png");
    let said = json!({"key": "w-1", "text": "Put it there.", "pictures": ["p-1", "p-2"]});
    say(&page, &key, &said);
    // A server that was put back to an earlier version has no such address at all.
    for _ in ["looking", "taking", "going on"] {
        lab.server.omit_route_once("GET", &bytes(&key, "p-1"));
    }
    resume(&lab, &key);
    let heard = prompt(&lab, 2);
    assert!(heard.contains("- not there any more"), "{heard}");
    assert!(heard.contains(": old.png\n"), "{heard}");
    assert_eq!(seen(&lab, "implement", 2, "p-2"), SHOT);
}

#[test]
fn the_copy_of_a_picture_that_is_taken_back_before_the_run_has_it_does_not_stay() {
    let lab = watched("", "");
    let (run, key) = Waiting::on(&lab, 105);
    let theirs = page(&lab);
    let page = page(&lab);
    let taken_back = format!("/ui/api/runs/{key}/words?key=w-1");
    lab.server.meanwhile("GET", &bytes(&key, "p-1"), move || {
        theirs.take_away(&taken_back).unwrap();
    });
    send(&page, &key, "p-1", "cart.png");
    let said = json!({"key": "w-1", "text": "Put it there.", "pictures": ["p-1"]});
    say(&page, &key, &said);
    // It takes words only when it has their copies.
    until("the picture was copied", || {
        lab.server.requests_to(&take(&key)) == 1
    });
    let asked = lab.server.requests_to(&words(&key));
    until("the run asked again", || {
        lab.server.requests_to(&words(&key)) >= asked + 2
    });
    assert!(!copies(&lab, &key).exists());
    fs::remove_file(lab.bin.join("ci-slow")).unwrap();
    assert!(run.ended().0);
    assert_eq!(lab.calls("implement"), 1);
}

#[test]
fn a_run_ends_without_waiting_for_a_picture_that_is_on_its_way() {
    let lab = watched("", "");
    let (run, key) = Waiting::on(&lab, 106);
    let (arrives, held) = channel::<()>();
    lab.server.meanwhile("GET", &bytes(&key, "p-1"), move || {
        let _ = held.recv();
    });
    let page = page(&lab);
    send(&page, &key, "p-1", "cart.png");
    let said = json!({"key": "w-1", "text": "Put it there.", "pictures": ["p-1"]});
    say(&page, &key, &said);
    until("the picture is on its way", || {
        lab.server.requests_to(&bytes(&key, "p-1")) == 1
    });
    fs::remove_file(lab.bin.join("ci-slow")).unwrap();
    let started = Instant::now();
    let (is_done, out) = run.ended();
    assert!(is_done && out.contains("waits for you on"), "{out}");
    // The request itself is given up only after more than two minutes.
    assert!(started.elapsed() < Duration::from_secs(60));
    drop(arrives);
    assert!(!copies(&lab, &key).exists());
    assert_eq!(lab.server.requests_to(&take(&key)), 0, "they wait on");
}

#[test]
fn a_picture_told_from_the_terminal_is_what_the_agent_sees_and_stays_until_others_replace_it() {
    let lab = watched("", "");
    let item = lab.item(107, "Skip refunds of zero");
    let run = Lab::key(&lab.yw(&["run", &item]));
    let shot = picture_file(&lab, "cart total.png", SHOT);
    let other = picture_file(&lab, "other.png", OTHER);
    let key = |picture: &Value| picture["key"].as_str().unwrap().to_owned();

    let first = told(&lab, &[&run, "Put it there.", "--picture", &shot]);
    let sent = first["pictures"][0].clone();
    let size = SHOT.len();
    let shown = json!({"key": sent["key"], "name": "cart total.png", "kind": "png", "size": size});
    assert_eq!(first["pictures"], json!([shown]), "{first}");
    let instead = told(&lab, &[&run, "Put the total there.", "--instead"]);
    assert!(instead.get("pictures").is_none(), "{instead}");
    resume(&lab, &run);
    let heard = prompt(&lab, 2);
    assert!(heard.contains("Put the total there."), "{heard}");
    assert_eq!(seen(&lab, "implement", 2, &key(&sent)), SHOT);

    let before = told(&lab, &[&run, "And here.", "--picture", &shot]);
    let instead = [
        "run",
        "tell",
        &run,
        "And there.",
        "--instead",
        "--picture",
        &other,
        "--picture",
        &shot,
    ];
    let said = text(&lab.yw(&instead).stdout);
    assert!(said.starts_with("Told, with 2 pictures. Run "), "{said}");
    resume(&lab, &run);
    let heard = prompt(&lab, 3);
    assert!(!heard.contains(&key(&before["pictures"][0])), "{heard}");
    let saw = heard
        .lines()
        .filter_map(|line| line.split_once("/word-pictures/")?.1.split_once(".png: "))
        .map(|(picture, name)| (seen(&lab, "implement", 3, picture), name));
    assert_eq!(
        saw.collect::<Vec<_>>(),
        [
            (OTHER.to_vec(), "other.png"),
            (SHOT.to_vec(), "cart total.png")
        ],
        "{heard}"
    );
}

#[test]
fn pictures_of_words_that_are_not_taken_do_not_stay_with_the_run() {
    let lab = watched("", "");
    fs::write(lab.bin.join("ask-implement"), "").unwrap();
    let item = lab.item(108, "Skip refunds of zero");
    let run = Lab::key(&lab.yw(&["run", &item]));
    let page = page(&lab);
    // Room for one more picture is left.
    for n in 1..WordPictures::MOST_OF_RUN {
        send(&page, &run, &format!("p-{n}"), "cart.png");
    }
    let shot = picture_file(&lab, "cart.png", SHOT);
    let other = picture_file(&lab, "other.png", OTHER);
    let refused = |pictures: &[&str], code: &str| {
        let args = [&["run", "tell", "--json", &run, "Put it there."], pictures].concat();
        let refused = lab.yw(&args);
        assert!(!refused.status.success(), "{}", text(&refused.stdout));
        let why: Value = serde_json::from_slice(&refused.stdout)
            .unwrap_or_else(|_| panic!("{}", text(&refused.stderr)));
        assert_eq!(why["error"]["code"], code, "{why}");
        why["error"]["message"].as_str().unwrap().to_owned()
    };
    // The run's own process asked for words before.
    let before = lab.server.requests_to(&words(&run));
    let why = refused(
        &["--picture", &shot, "--picture", &other],
        "too_many_pictures",
    );
    assert!(why.starts_with(&format!("{other}: ")), "{why}");
    let after = lab.server.requests_to(&words(&run));
    assert_eq!(after, before, "nothing was said");

    // The run takes a picture each time, so the one before it is gone.
    refused(&["--picture", &shot], "run_asks");
    refused(&["--picture", &other], "run_asks");
}
