//! `yw run tell` with what a member asks of a run together with their words.

use serde_json::{Value, json as fields};
use time::OffsetDateTime;

use yw_client::api::NewRunWords;
use yw_client::server_url::ServerUrl;
use yw_client::token::Token;
use yw_client::{Client, ClientOptions};
use yw_domain::ids::ItemId;
use yw_domain::item::SendingKey;
use yw_domain::run::agents::{AgentProgramName, RunAgent};
use yw_domain::run::sessions::{RunSessions, SessionNumber};
use yw_domain::run::turns::{GoBack, GoBackTo, RunTurn, RunTurns, TurnFiles, TurnNumber};
use yw_domain::run::wishes::{WishKind, WordsWish};
use yw_domain::run::words::RunWords;
use yw_domain::run::{RunItem, RunItems, RunKey, RunReport, RunStanding, RunState};

use crate::support::{API_REMOTE, Setup, json, status, text};

const RUN: &str = "r-0123456789ab";

/// Reports a run of Bob's at work on `item`, whose agent ended one turn, on a machine that can do every
/// wish.
fn report(setup: &Setup, item: u64) {
    let agent = RunAgent {
        program: AgentProgramName::parse("some-agent").unwrap(),
        model: None,
        effort: None,
    };
    let sessions = RunSessions::begun(None, agent, OffsetDateTime::UNIX_EPOCH);
    let turn = RunTurn {
        number: TurnNumber::new(1).unwrap(),
        session: SessionNumber::FIRST,
        at: OffsetDateTime::UNIX_EPOCH,
        files: TurnFiles::Can,
        left_talk: false,
        left_work: false,
    };
    let turns = RunTurns::new(vec![turn], Vec::new()).unwrap();
    let report = RunReport {
        seq: 1,
        standing: RunStanding {
            state: RunState::Implementing,
            held_up: false,
            round: 1,
            checks: None,
        },
        reason: None,
        items: RunItems::new(vec![RunItem {
            item: ItemId(item),
            claimed_at: None,
        }])
        .unwrap(),
        machine: None,
        spending: None,
        story: None,
        pipeline: None,
        sessions: Some(sessions.with_turns(turns).taking(WishKind::all().collect())),
    };
    let (client, run) = bobs_client(setup);
    done(client.report_run(&run, &report)).unwrap();
}

/// What Bob's page says of his run, which waits in place of the words under `instead_of`.
fn asks_on_the_page(setup: &Setup, instead_of: &str, back: GoBack) {
    let words = NewRunWords {
        key: SendingKey::parse("w-page").unwrap(),
        text: RunWords::parse("Try it by hand.").unwrap(),
        instead_of: SendingKey::parse(instead_of).ok(),
        pictures: None,
        wish: Some(Some(WordsWish::to_go_back(back))),
    };
    let (client, run) = bobs_client(setup);
    done(client.say_to_run(&run, &words)).unwrap();
}

fn bobs_client(setup: &Setup) -> (Client, RunKey) {
    let client = Client::new(
        ServerUrl::parse(&setup.server.url()).unwrap(),
        Token::parse(&setup.bob.token).unwrap(),
        ClientOptions::default(),
    );
    (client.unwrap(), RunKey::parse(RUN).unwrap())
}

/// What comes of `asking`.
fn done<T>(asking: impl Future<Output = T>) -> T {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(asking)
}

#[test]
fn a_member_tells_a_run_what_it_does_with_their_words_and_hears_what_will_happen() {
    let setup = Setup::new();
    let api = setup.checkout("api", Some("api"), API_REMOTE);
    let yw = |args: &[&str]| {
        let out = setup.yw(&setup.bob, &api).args(args).output().unwrap();
        assert_eq!(status(&out), 0, "{args:?}: {}", text(&out.stderr));
        out
    };
    let made = yw(&["new", "Round the bill", "--json"]);
    report(&setup, json(&made)["item"]["id"].as_u64().unwrap());
    let page = setup.server.browser(&setup.bob).unwrap();
    let waits = || page.read(&format!("/ui/api/runs/{RUN}/steps")).unwrap()["words"].clone();
    let tell = |rest: &[&str]| yw(&[&["run", "tell", RUN], rest].concat());

    let both = ["Start over.", "--new-session", "--profile", "fast"];
    let told = text(&tell(&both).stdout);
    let hears = format!(
        "Told. Run {RUN} hears it between two pieces of its work, in a new session, with the agent of \
         the profile fast. "
    );
    assert!(told.starts_with(&hears), "{told}");
    let wish = fields!({"new_session": true, "agents": {"profile": "fast"}});
    assert_eq!(waits()["wish"], wish);

    let added = json(&tell(&["Start over, please.", "--instead", "--json"]));
    assert_eq!(added["wish"], wish, "it stays: {added}");
    assert_eq!(waits()["text"], "Start over, please.");
    assert_eq!(waits()["wish"], wish);

    let usual = tell(&["Start over.", "--instead", "--usual-agent"]);
    let told = text(&usual.stdout);
    let hears = "its work, with the usual agent of its machine. ";
    assert!(told.contains(hears), "{told}");

    let last = waits()["key"].as_str().unwrap().to_owned();
    let to = GoBackTo::After(TurnNumber::new(1).unwrap());
    asks_on_the_page(&setup, &last, GoBack { to, files: true });
    let told = text(&tell(&["Try it by hand, please.", "--instead"]).stdout);
    let hears =
        "its work, once it went back to the end of turn 1, with the files as they were then. ";
    assert!(told.contains(hears), "{told}");

    let without = json(&tell(&["Go on.", "--instead", "--as-now", "--json"]));
    assert_eq!(without.get("wish"), None, "{without}");
    assert_eq!(waits().get("wish"), None);

    tell(&["Start over.", "--instead", "--new-session"]);
    tell(&["--take-back"]);
    assert_eq!(waits(), Value::Null);
}

#[test]
fn a_server_that_knows_no_sessions_of_runs_hears_of_no_wish_and_gets_no_picture_for_it() {
    let setup = Setup::new();
    let api = setup.checkout("api", Some("api"), API_REMOTE);
    let shot = api.join("shot.png");
    std::fs::write(&shot, b"\x89PNG\r\n\x1a\n\xff\0").unwrap();
    setup.server.omit_route_once("GET", "/v1/runs/capabilities");
    let shot = shot.to_str().unwrap();
    let asks = [
        "run",
        "tell",
        RUN,
        "Start over.",
        "--instead",
        "--picture",
        shot,
        "--new-session",
        "--json",
    ];
    let refused = setup.yw(&setup.bob, &api).args(asks).output().unwrap();
    assert_ne!(status(&refused), 0);
    let why = json(&refused)["error"].clone();
    assert_eq!(why["code"], "run_sessions_unsupported", "{why}");
    let says = why["message"].as_str().unwrap();
    assert!(says.starts_with("Upgrade the yw server"), "{says}");
    let asked = setup.server.request_paths();
    assert!(!asked.iter().any(|path| path.contains(RUN)), "{asked:?}");
}
