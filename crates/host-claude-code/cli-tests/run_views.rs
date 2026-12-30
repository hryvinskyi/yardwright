//! What the story of a run says of how its change looks, and the pictures that reach the server after
//! it.

use std::io::Write as _;
use std::net::TcpStream;
use std::sync::Arc;
use std::sync::mpsc;

use serde_json::json;
use yw_domain::run::view::{After, PictureDigest, ShownView};
use yw_fake_endpoints::{FakeHttp, HttpAnswer, HttpRequest};

use super::checks::append;
use super::publication::{STORY, says_instead, tells_a_story};
use super::run_reports::kept;
use super::*;

/// How long anything a test waits for may take.
const PATIENCE: Duration = Duration::from_secs(90);

fn until(what: &str, mut holds: impl FnMut() -> bool) {
    let deadline = Instant::now() + PATIENCE;
    while !holds() {
        assert!(Instant::now() < deadline, "never: {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The beginning of a PNG file, as wide as `width` pixels.
fn picture(width: u8) -> Vec<u8> {
    let mut file = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0".to_vec();
    file.extend([width, 0, 0, 0, 1]);
    file
}

const BEFORE: u8 = 2;
const AFTER: u8 = 3;

/// Has the runs of the lab take a picture of the view `cart`, another one after the work than before.
fn takes_pictures(lab: &Lab) {
    let bin = lab.bin.display();
    fs::write(lab.bin.join("before.png"), picture(BEFORE)).unwrap();
    fs::write(lab.bin.join("after.png"), picture(AFTER)).unwrap();
    append(
        lab,
        &format!(
            "[[run.views]]\nname = \"cart\"\ncommand = \"cp '{bin}'/$YW_VIEW.png $YW_VIEW_FILE\"\n"
        ),
    );
}

/// Has the implementer tell a story, and say in it that `views` show the change, or why none does.
fn tells_of_views(lab: &Lab, views: &str, no_views: &str) {
    tells_a_story(lab);
    let why = "\"why\":\"They cost a fee.\"";
    let looks = format!("\"views\":{views},\"no_views\":\"{no_views}\",{why}");
    says_instead(lab, why, &looks);
}

const CART: &str = r#"[{"name":"cart","caption":"The fee is in '"$PWD"'/cart"},{"name":"basket","caption":"Not there"}]"#;

/// The words for [`CART`] that others read.
const CAPTION: &str = "The fee is in cart";

/// A run whose agent asked something first, so that its key is known before it publishes: its item and
/// its key.
fn asking(lab: &Lab, number: u32) -> (String, String) {
    let item = lab.item(number, "Skip refunds of zero");
    fs::write(lab.bin.join("ask-implement"), "").unwrap();
    let asked = lab.yw(&["run", &item]);
    assert!(asked.status.success(), "{}", text(&asked.stderr));
    (item, Lab::key(&asked))
}

/// The run `key` goes on to its pull request.
fn answer(lab: &Lab, key: &str) -> std::process::Output {
    let answered = lab.yw(&["run", "answer", key, "No fee is charged."]);
    assert!(answered.status.success(), "{}", text(&answered.stderr));
    answered
}

/// The one view of the story that the server keeps of the run.
fn view(lab: &Lab, item: &str, key: &str) -> ShownView {
    let story = kept(lab, item, key).story.unwrap().story;
    let [view] = story.views() else {
        panic!("{:?}", story.views());
    };
    view.clone()
}

/// What the pictures of `view` are known by: before the work, then after it.
fn digests(view: &ShownView) -> [PictureDigest; 2] {
    let After::Picture(after) = view.after() else {
        panic!("{view:?}");
    };
    [view.before().unwrap(), after].map(|picture| picture.sha256().clone())
}

/// What the pictures of the lab are known by, before a run took any.
fn expected(lab: &Lab) -> [PictureDigest; 2] {
    ["before.png", "after.png"].map(|name| {
        let sum = Command::new("shasum")
            .args(["-a", "256"])
            .arg(lab.bin.join(name))
            .output()
            .unwrap();
        let sum = text(&sum.stdout);
        PictureDigest::parse(sum.split_whitespace().next().unwrap()).unwrap()
    })
}

/// What the server has of the pictures.
fn arrived(lab: &Lab, key: &str, digests: &[PictureDigest; 2]) -> [Option<Vec<u8>>; 2] {
    digests
        .each_ref()
        .map(|sha256| lab.server.run_picture(&lab.alice, key, sha256).ok())
}

fn both() -> [Option<Vec<u8>>; 2] {
    [Some(picture(BEFORE)), Some(picture(AFTER))]
}

fn sent_pictures(lab: &Lab) -> usize {
    let paths = lab.server.request_paths();
    paths
        .iter()
        .filter(|path| path.contains("/pictures/"))
        .count()
}

/// The last report of the run as it travelled.
fn last_report(lab: &Lab, key: &str) -> Value {
    let route = format!("PUT /v1/runs/{key}\n");
    let log = lab.server.request_log();
    let last = log.iter().rfind(|request| request.starts_with(&route));
    serde_json::from_str(last.unwrap().split_once("\n\n").unwrap().1).unwrap()
}

/// Lets the directory of the test be removed: that of the pictures keeps its files from being changed.
struct Frees<'l>(&'l Lab);

impl Drop for Frees<'_> {
    fn drop(&mut self) {
        let _ = Command::new("chmod")
            .arg("-R")
            .arg("u+w")
            .arg(self.0.root.path())
            .output();
    }
}

#[test]
fn a_run_without_views_tells_and_prints_nothing_of_them_whatever_its_agent_names() {
    let lab = lab(true);
    tells_of_views(&lab, CART, "Nothing on a page changed.");
    let item = lab.item(300, "Skip refunds of zero");
    let ran = lab.yw(&["run", &item]);
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    assert_eq!(text(&ran.stderr), "");
    let key = Lab::key(&ran);

    assert_eq!(
        last_report(&lab, &key)["story"],
        json!({
            "title": "Skip refunds of zero",
            "why": "They cost a fee.",
            "changes": ["Refunds of zero are free.", "The fee is shown."],
            "checks": ["tests"],
            "pull": "acme/api#7",
            "shared": false,
        })
    );
    assert_eq!(sent_pictures(&lab), 0);
    let written = fs::read_to_string(lab.journal(&key).with_file_name("report.json")).unwrap();
    assert!(!written.contains("wanted"), "{written}");
    let log = text(&lab.yw(&["run", "log", &key]).stdout);
    let story = "Skip refunds of zero\nWhy: They cost a fee.\nWhat changed:\n\
                 - Refunds of zero are free.\n- The fee is shown.\nChecked: tests\n\
                 Pull request: acme/api#7\n\n";
    assert!(log.starts_with(story), "{log}");
    let told: Value =
        serde_json::from_slice(&lab.yw(&["run", "log", &key, "--json"]).stdout).unwrap();
    let mut parts: Vec<_> = told.as_object().unwrap().keys().collect();
    parts.sort();
    assert_eq!(parts, ["events", "outputs", "run", "story", "turns"]);
}

#[test]
fn a_pair_of_pictures_reaches_the_server_after_the_story_and_the_pull_request_names_neither() {
    let lab = lab(true);
    let _frees = Frees(&lab);
    let settings = lab.api.join(".git/yw/run.toml");
    let written = fs::read_to_string(&settings).unwrap();
    let described = written.replacen("[[run.checks]]", "describe = true\n[[run.checks]]", 1);
    fs::write(&settings, described).unwrap();
    takes_pictures(&lab);
    tells_of_views(&lab, CART, "");
    let item = lab.item(301, "Skip refunds of zero");
    let ran = lab.yw(&["run", &item]);
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    let key = Lab::key(&ran);

    let view = view(&lab, &item, &key);
    assert_eq!((view.name().as_str(), view.caption()), ("cart", CAPTION));
    let After::Picture(after) = view.after() else {
        panic!("{view:?}");
    };
    let head = git(&lab.remote(), &["rev-parse", &lab.branch(&item)]);
    assert_eq!(after.commit().as_str(), head.trim());
    assert_eq!(arrived(&lab, &key, &digests(&view)), both());
    let printed = text(&ran.stderr);
    assert!(
        printed
            .lines()
            .filter(|line| line.contains("pictures"))
            .count()
            <= 1,
        "{printed}"
    );

    let body = fs::read_to_string(lab.bin.join("body")).unwrap();
    assert!(body.starts_with(STORY), "{body}");
    for untold in [CAPTION, "cart", "picture", &lab.server.url()] {
        assert!(!body.contains(untold), "{untold}: {body}");
    }

    let folder = lab.journal(&key).with_file_name("views");
    let folder = fs::canonicalize(folder).unwrap();
    let file = |side: &str| folder.join(format!("cart-{side}.png"));
    let log = text(&lab.yw(&["run", "log", &key]).stdout);
    let looks = format!(
        "How it looks:\n- {CAPTION}\n  Before: {}\n  After: {}\nChecked: tests\n",
        file("before").display(),
        file("after").display()
    );
    assert!(log.contains(&looks), "{log}");
    let told: Value =
        serde_json::from_slice(&lab.yw(&["run", "log", &key, "--json"]).stdout).unwrap();
    assert_eq!(
        told["views"],
        json!([{
            "name": "cart",
            "caption": CAPTION,
            "before": {"file": file("before")},
            "after": {"file": file("after")},
        }])
    );
}

#[test]
fn a_run_with_nothing_to_see_says_why_in_place_of_views() {
    let lab = lab(true);
    let _frees = Frees(&lab);
    takes_pictures(&lab);
    tells_of_views(&lab, "[]", "Only the fee changed.");
    let item = lab.item(302, "Skip refunds of zero");
    let ran = lab.yw(&["run", &item]);
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    let key = Lab::key(&ran);
    let story = kept(&lab, &item, &key).story.unwrap().story;
    assert_eq!(story.no_views(), Some("Only the fee changed."));
    assert!(story.views().is_empty());
    assert_eq!(sent_pictures(&lab), 0);
    let log = text(&lab.yw(&["run", "log", &key]).stdout);
    assert!(
        log.contains("How it looks: Only the fee changed.\n"),
        "{log}"
    );
}

/// Has the process that publishes the run `key` end while the server has only its first picture, whose
/// arrival that process does not hear of.
fn cut_off(lab: &Lab, key: &str) -> [PictureDigest; 2] {
    let digests = expected(lab);
    let first = format!("/v1/runs/{key}/pictures/{}", digests[0].as_str());
    let running = lab
        .process(&["run", "answer", key, "No fee is charged."])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    let mut running = running.unwrap();
    let pid = running.id().to_string();
    lab.server.meanwhile("PUT", &first, move || {
        let killed = Command::new("kill").args(["-KILL", &pid]).status();
        assert!(killed.unwrap().success());
    });
    assert!(!running.wait().unwrap().success());
    assert_eq!(
        arrived(lab, key, &digests),
        [Some(picture(BEFORE)), None],
        "the server has the first one alone"
    );
    digests
}

#[test]
fn a_delivery_cut_off_is_ended_by_the_next_process_that_tells_of_the_run() {
    let lab = lab(true);
    let _frees = Frees(&lab);
    takes_pictures(&lab);
    tells_of_views(&lab, CART, "");
    let (_, key) = asking(&lab, 303);
    let digests = cut_off(&lab, &key);

    let listed = lab.yw(&["run", "status", "--json"]);
    assert!(listed.status.success(), "{}", text(&listed.stderr));
    assert_eq!(arrived(&lab, &key, &digests), both());
    let is_said = text(&listed.stderr).contains(&format!("Run {key} still sends its pictures"));
    assert!(is_said, "{}", text(&listed.stderr));
    serde_json::from_slice::<Value>(&listed.stdout).unwrap();

    let before = sent_pictures(&lab);
    let again = lab.yw(&["run", "status"]);
    assert_eq!(text(&again.stderr), "");
    assert_eq!(sent_pictures(&lab), before, "nothing is left to send");
}

#[test]
fn the_pictures_of_a_run_wait_until_the_server_was_told_of_every_run() {
    let lab = lab(true);
    let _frees = Frees(&lab);
    takes_pictures(&lab);
    tells_of_views(&lab, CART, "");
    let runs = [304, 305].map(|number| {
        let (_, key) = asking(&lab, number);
        let digests = cut_off(&lab, &key);
        let report = lab.journal(&key).with_file_name("report.json");
        let mut written: Value =
            serde_json::from_str(&fs::read_to_string(&report).unwrap()).unwrap();
        // The answer to the report was lost too.
        assert_eq!(written["fate"].take(), "taken");
        written["fate"] = json!("unheard");
        fs::write(&report, written.to_string()).unwrap();
        (key, digests)
    });

    let before = lab.server.request_paths().len();
    let listed = lab.yw(&["run", "status"]);
    assert!(listed.status.success(), "{}", text(&listed.stderr));
    for (key, digests) in &runs {
        assert_eq!(arrived(&lab, key, digests), both());
    }
    let paths = lab.server.request_paths().split_off(before);
    let first = |part: &str| paths.iter().position(|path| path.contains(part));
    let picture = first("/pictures/").unwrap();
    for (key, _) in &runs {
        let told = paths.iter().position(|path| path.ends_with(key.as_str()));
        assert!(told.unwrap() < picture, "{paths:?}");
    }
}

#[test]
fn a_run_whose_pictures_did_not_get_through_has_its_next_turn_after_the_others() {
    let lab = lab(true);
    let _frees = Frees(&lab);
    takes_pictures(&lab);
    tells_of_views(&lab, CART, "");
    // By their keys the first one comes first, whose pictures wait for longer too.
    let mut keys = [306, 307].map(|number| asking(&lab, number).1);
    keys.sort();
    let [first, second] = &keys;
    let digests = keys.each_ref().map(|key| cut_off(&lab, key));
    let folder = lab.journal(second).parent().unwrap().to_owned();
    let away = lab.root.path().join("away");
    fs::rename(&folder, &away).unwrap();
    let kept_back = format!("/v1/runs/{first}/pictures/{}", digests[0][0].as_str());
    lab.server.omit_route_once("PUT", &kept_back);
    let tried = lab.yw(&["run", "status"]);
    assert!(tried.status.success(), "{}", text(&tried.stderr));
    assert_eq!(arrived(&lab, first, &digests[0])[1], None);
    fs::rename(&away, &folder).unwrap();

    let before = lab.server.request_paths().len();
    let listed = lab.yw(&["run", "status"]);
    assert!(listed.status.success(), "{}", text(&listed.stderr));
    let paths = lab.server.request_paths().split_off(before);
    let turns = keys.each_ref().map(|key| {
        let pictures = format!("/v1/runs/{key}/pictures/");
        paths.iter().position(|path| path.starts_with(&pictures))
    });
    assert!(turns[1].unwrap() < turns[0].unwrap(), "{paths:?}");
    assert_eq!(arrived(&lab, first, &digests[0]), both());
}

#[test]
fn a_listener_sends_what_is_left_beside_its_other_work_and_does_not_stay_for_it() {
    let lab = lab(true);
    let _frees = Frees(&lab);
    takes_pictures(&lab);
    tells_of_views(&lab, CART, "");
    let (_, key) = asking(&lab, 304);
    let digests = cut_off(&lab, &key);

    // The server keeps its answer to the first picture back for as long as the test wants.
    let (let_go, held) = mpsc::channel::<()>();
    let (tells, begun) = mpsc::channel();
    let first = format!("/v1/runs/{key}/pictures/{}", digests[0].as_str());
    lab.server.meanwhile("PUT", &first, move || {
        tells.send(()).unwrap();
        let _ = held.recv();
    });
    let listening = |errors: Stdio| {
        let mut command = lab.process(&["run", "listen"]);
        command.stdin(Stdio::null()).stdout(Stdio::null());
        command.stderr(errors).spawn().unwrap()
    };
    let interrupt = |listener: &std::process::Child| {
        let pid = listener.id().to_string();
        let sent = Command::new("kill").args(["-INT", &pid]).status();
        assert!(sent.unwrap().success());
    };
    let asked = || {
        let paths = lab.server.request_paths();
        paths
            .iter()
            .filter(|path| path.contains("listener"))
            .count()
    };
    let mut listener = listening(Stdio::null());
    begun.recv_timeout(PATIENCE).unwrap();
    let then = asked();
    until("the listener goes on asking", || asked() >= then + 3);
    assert_eq!(arrived(&lab, &key, &digests)[1], None);
    interrupt(&listener);
    let from = Instant::now();
    listener.wait().unwrap();
    assert!(
        from.elapsed() < Duration::from_secs(20),
        "{:?}",
        from.elapsed()
    );
    drop(let_go);
    assert_eq!(arrived(&lab, &key, &digests)[1], None);

    let mut next = listening(Stdio::null());
    until("the server has both pictures", || {
        arrived(&lab, &key, &digests) == both()
    });
    interrupt(&next);
    next.wait().unwrap();
}

/// Has the lab talk to its server through one that leaves `wanted` out of what it answers, as a server
/// that keeps no pictures does.
fn through_an_older_server(lab: &Lab) -> FakeHttp {
    let address = lab.server.url().trim_start_matches("http://").to_owned();
    let between = FakeHttp::responding(Arc::new(move |request: &HttpRequest| {
        passed_on(&address, request)
    }))
    .unwrap();
    let mut login = lab
        .process(&["login", "--server", &between.url()])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut input = login.stdin.take().unwrap();
    writeln!(input, "{}", lab.alice.token).unwrap();
    drop(input);
    assert!(login.wait().unwrap().success());
    let config = lab.api.join(".yw.toml");
    let named = fs::read_to_string(&config).unwrap();
    fs::write(&config, named.replace(&lab.server.url(), &between.url())).unwrap();
    git(&lab.api, &["commit", "-q", "-a", "-m", "Another server"]);
    git(
        &lab.api,
        &["push", lab.remote().to_str().unwrap(), "main:main"],
    );
    between
}

/// What the server at `address` answers to `request`, without `wanted`.
fn passed_on(address: &str, request: &HttpRequest) -> HttpAnswer {
    let mut stream = TcpStream::connect(address).unwrap();
    let is_own = |name: &str| matches!(name, "connection" | "accept-encoding");
    let mut head = format!("{} {} HTTP/1.1\r\n", request.method, request.path);
    for (name, value) in request.headers.iter().filter(|(name, _)| !is_own(name)) {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("connection: close\r\n\r\n");
    stream.write_all(head.as_bytes()).unwrap();
    stream.write_all(&request.body).unwrap();
    let mut answered = Vec::new();
    stream.read_to_end(&mut answered).unwrap();
    let answered = text(&answered);
    let (head, body) = answered.split_once("\r\n\r\n").unwrap();
    let status = head.split(' ').nth(1).unwrap().parse().unwrap();
    let body = match serde_json::from_str::<Value>(body) {
        Ok(mut body) if body.get("wanted").is_some() => {
            body.as_object_mut().unwrap().remove("wanted");
            body.to_string()
        }
        _ => body.to_owned(),
    };
    HttpAnswer::new(status, &body)
}

#[test]
fn a_server_that_keeps_no_pictures_is_sent_none_and_the_run_ends_as_any_other() {
    let lab = lab(true);
    let _frees = Frees(&lab);
    let _between = through_an_older_server(&lab);
    takes_pictures(&lab);
    tells_of_views(&lab, CART, "");
    let (item, key) = asking(&lab, 305);
    let answered = answer(&lab, &key);
    assert!(text(&answered.stdout).contains("waits for you on acme/api#7"));
    assert_eq!(text(&answered.stderr), "");
    assert_eq!(view(&lab, &item, &key).caption(), CAPTION);
    assert_eq!(sent_pictures(&lab), 0);

    let before = lab.server.requests();
    let of_the_run = |paths: &[String]| paths.iter().filter(|path| path.contains(&key)).count();
    lab.yw(&["run", "status"]);
    let since = lab.server.request_paths().split_off(before);
    assert_eq!(of_the_run(&since), 0, "nothing is due: {since:?}");
}
