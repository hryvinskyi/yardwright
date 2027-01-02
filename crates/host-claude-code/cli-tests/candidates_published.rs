//! An approved candidate that a member has published from the browser, by their machine.

use yw_domain::member::Role;
use yw_test_server::{Publisher, two_repositories};

use super::candidates::{asked, change};
use super::candidates_checked::{checked, ended, look, published_by, scenario, told};
use super::*;

/// What the file says where a member may publish from the browser.
const FROM_BROWSER: &str = "from_browser = true\n";

/// The project whose candidate `release` passed on the machine of `alice`, and a program that publishes it.
struct Shop {
    lab: Lab,
    publisher: Publisher,
    id: String,
}

impl Shop {
    /// One whose program does what the `script` says. `more` stands in the file of what publishes the
    /// candidate, which is approved.
    fn approving(script: &str, more: &str) -> Self {
        let lab = lab(true);
        change(&lab, "totals");
        scenario(&lab, "exit 1", "true");
        let publisher = Publisher::new(&lab.root.path().join("deploy"));
        published_by(&lab, &publisher, &format!("timeout = \"1s\"\n{more}"));
        publisher.does(script).unwrap();
        let id = checked(&lab, &["--change=totals"]);
        for decision in [&["propose", &id][..], &["approve", &id, "--yes"]] {
            let decided = lab.yw(&[&["candidate"], decision].concat());
            assert!(decided.status.success(), "{}", text(&decided.stderr));
        }
        Self { lab, publisher, id }
    }

    /// The first digits of the candidate's name.
    fn short(&self) -> &str {
        &self.id[..12]
    }

    /// Its proposal as the server has it.
    fn proposal(&self) -> Value {
        told(&self.lab, &["candidate", "proposal", &self.id])["proposal"].take()
    }

    /// An ask under `key` to publish what is proposed.
    fn publish(&self, key: &str) -> Value {
        let proposal = &self.proposal()["id"];
        json!({"do": "publish", "key": key, "candidate": self.id, "proposal": proposal})
    }

    /// Asks for that under `key`, and answers how the process of it ended.
    fn published(&self, browser: &Browser, key: &str) -> Value {
        assert_eq!(asked(browser, &self.publish(key)), "began");
        let (state, here) = ended(browser);
        assert_eq!(here["processes"][0]["key"], key, "{here}");
        state
    }
}

#[test]
fn a_candidate_that_is_asked_for_twice_goes_out_once_and_nobody_stops_it_on_the_way() {
    let shop = Shop::approving(
        r#"case $(of method) in
publish) touch begun; until_there go; does; taken ;;
published) if is_done; then is_live; else absent; fi ;;
esac"#,
        FROM_BROWSER,
    );
    let _ends = Ends(&shop.lab);
    let _listener = Listener::start(&shop.lab, &[]);
    let browser = browser(&shop.lab);
    let one = shop.publish("one-key");
    let other = shop.publish("other-key");
    assert_eq!(asked(&browser, &one), "began");
    let begun = shop.publisher.beside("begun");
    until("the program is asked to publish", || begun.exists());

    assert_eq!(asked(&browser, &one), "began");
    assert_eq!(asked(&browser, &other), json!({"refused": "runs"}));
    let stop = json!({"do": "stop", "key": "one-key"});
    assert_eq!(asked(&browser, &stop), "over");
    shop.publisher.put("go").unwrap();
    let (state, here) = ended(&browser);
    assert_eq!(state, json!({"kind": "done"}), "{here}");
    assert_eq!(here["processes"].as_array().unwrap().len(), 1, "{here}");
    let proposal = shop.proposal();
    assert_eq!(proposal["end"]["kind"], "published", "{proposal}");

    // Whoever asks for it once more has what they want.
    assert_eq!(
        shop.published(&browser, "other-key"),
        json!({"kind": "done"})
    );
    assert_eq!(shop.publisher.calls("publish"), 1);
}

#[test]
fn a_base_that_moved_is_told_in_the_browser_and_nothing_goes_out() {
    let shop = Shop::approving("absent", FROM_BROWSER);
    let _ends = Ends(&shop.lab);
    let api = &shop.lab.api;
    let main = || git(api, &["rev-parse", "main"])[..12].to_owned();
    let before = main();
    git(api, &["commit", "-q", "--allow-empty", "-m", "Move on"]);
    let _listener = Listener::start(&shop.lab, &[]);
    let words = format!(
        "Candidate {} is not what the project would let out now, so it is not published:\n  \
         its base was at {before}, and main is at {} now\n\
         Check the changes again and propose what they make: yw candidate check release",
        shop.short(),
        main()
    );
    let refused = json!({"kind": "refused", "code": "candidate_outdated", "words": words});
    assert_eq!(shop.published(&browser(&shop.lab), "one-key"), refused);
    assert_eq!(shop.publisher.calls("publish"), 0);
    assert_eq!(shop.proposal()["state"], "approved");
}

#[test]
fn a_file_that_does_not_say_otherwise_leaves_publishing_to_the_terminal() {
    let shop = Shop::approving(
        r#"case $(of method) in
publish) does; taken ;;
published) if is_done; then is_live; else absent; fi ;;
esac"#,
        "",
    );
    let _ends = Ends(&shop.lab);
    let _listener = Listener::start(&shop.lab, &[]);
    let browser = browser(&shop.lab);
    let told = asked(&browser, &shop.publish("one-key"));
    assert_eq!(told, json!({"refused": "not_from_browser"}));
    let here = look(&browser);
    assert_eq!(here["processes"], json!([]), "{here}");
    assert_eq!(shop.publisher.calls("published"), 0);

    let published = shop.lab.yw(&["candidate", "publish", &shop.id]);
    assert!(published.status.success(), "{}", text(&published.stderr));
    assert_eq!(shop.publisher.calls("publish"), 1);
}

#[test]
fn whoever_may_not_publish_is_refused_by_the_server_and_the_program_is_not_asked() {
    let shop = Shop::approving("absent", FROM_BROWSER);
    let _ends = Ends(&shop.lab);
    let server = &shop.lab.server;
    server.member(&shop.lab.alice, "bob", Role::Member).unwrap();
    let mut settings = two_repositories();
    settings["recipients"] =
        json!([{"name": "production", "approvers": ["alice"], "publishers": ["bob"]}]);
    server.settings(&shop.lab.alice, settings).unwrap();
    let _listener = Listener::start(&shop.lab, &[]);
    let state = shop.published(&browser(&shop.lab), "one-key");
    let said = (&state["kind"], &state["code"]);
    assert_eq!(
        said,
        (&json!("refused"), &json!("not_a_publisher")),
        "{state}"
    );
    assert_eq!(shop.publisher.calls("published"), 0);
}

#[test]
fn a_version_that_does_not_work_in_time_leaves_the_end_open_and_the_next_ask_goes_on_with_it() {
    let shop = Shop::approving(
        r#"case $(of method) in
publish) does; taken ;;
published) if [ -e works ]; then is_live; elif is_done; then taken; else absent; fi ;;
esac"#,
        FROM_BROWSER,
    );
    let _ends = Ends(&shop.lab);
    let _listener = Listener::start(&shop.lab, &[]);
    let browser = browser(&shop.lab);
    let words = format!(
        "The request to publish candidate {} was accepted as deploys/41, and its version does not work yet. \
         The same command goes on waiting.",
        shop.short()
    );
    let said = json!({"code": "not_live_yet", "words": words});
    let state = shop.published(&browser, "one-key");
    assert_eq!(state, json!({"kind": "unsure", "said": said}));

    shop.publisher.put("works").unwrap();
    let state = shop.published(&browser, "other-key");
    assert_eq!(state, json!({"kind": "done"}));
    assert_eq!(shop.proposal()["end"]["version"], "1.4.2");
    assert_eq!(shop.publisher.calls("publish"), 1);
}
