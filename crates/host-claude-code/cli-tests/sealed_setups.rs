//! What runs execute on a machine and what their agents are given, asked for by a page that seals with
//! the code of its terminal.

use ring::rand::SystemRandom;

use yw_client::api::ListenRequest;
use yw_client::sealing::{AskNumber, Code, Seal};
use yw_client::server_url::ServerUrl;
use yw_client::token::Token;
use yw_client::{Client, ClientOptions};
use yw_domain::report::MachineId;
use yw_domain::run::listener::{RestingRuns, RunMachine};
use yw_domain::run::setup::SetupWant;
use yw_domain::session::CheckoutToken;

use super::*;

#[path = "sealed_changes.rs"]
mod sealed_changes;
#[path = "sealed_pools.rs"]
mod sealed_pools;
#[path = "sealed_tools.rs"]
mod sealed_tools;

/// A command that nothing else says.
const COMMAND: &str = "./scripts/check --ledger blue-heron";

/// Settings whose only command is that one.
fn with_the_command(lab: &Lab) {
    let says = format!(
        "[run]\nbase = 'main'\nimplementer = 'claude-code'\ncopy = ['config/local.toml']\n\
         [[run.checks]]\nname = 'ledger'\ncommand = '{COMMAND}'\n"
    );
    fs::write(settings(lab), says).unwrap();
}

/// A machine that takes commands, listening at a terminal, and the code that this shows.
fn taking_commands(lab: &Lab) -> (Listener, String) {
    let mut listener = Listener::at_a_terminal(lab, &["--commands-from-browser"]);
    let shown = listener.says("with this code: ");
    let (_, code) = shown.split_once("with this code: ").unwrap();
    let code = code.to_owned();
    (listener, code)
}

/// A page that a person typed a code into.
struct Page<'b> {
    browser: &'b Browser,
    seal: Seal,
}

impl<'b> Page<'b> {
    fn with(browser: &'b Browser, code: &Code) -> Self {
        let listener = control(browser)["listeners"][0]["listener"].clone();
        let checkout = CheckoutToken::parse(listener.as_str().unwrap()).unwrap();
        let seal = Seal::new(code, &checkout).unwrap();
        Self { browser, seal }
    }

    /// The page of whoever typed what the terminal shows.
    fn typed(browser: &'b Browser, code: &str) -> Self {
        Self::with(browser, &Code::parse(code).unwrap())
    }

    fn sealed(&self, body: &str) -> (AskNumber, Value) {
        let random = SystemRandom::new();
        let (number, sealed) = self.seal.seal_ask(body.as_bytes(), &random).unwrap();
        (number, json!({"want": "sealed", "sealed": sealed}))
    }

    /// What the machine says under its seal in the `answer` to the ask `number`.
    fn opened(&self, number: &AskNumber, answer: &Value) -> Value {
        let sealed = answer["sealed"].as_str().unwrap_or_else(|| {
            panic!("the answer is not sealed: {answer}");
        });
        let body = self.seal.open_answer(number, sealed).unwrap();
        serde_json::from_slice(&body).unwrap()
    }

    fn asks(&self, body: &str) -> Value {
        let (number, ask) = self.sealed(body);
        self.opened(&number, &answer(self.browser, &ask))
    }

    fn reads(&self) -> Value {
        self.asks(r#"{"about":"commands","want":"read"}"#)
    }
}

fn says(lab: &Lab) -> String {
    fs::read_to_string(settings(lab)).unwrap()
}

/// The refusal of a change that these runs are in the way of.
fn at_work_are(runs: &[(&str, &str)]) -> Value {
    let mut runs = runs.to_vec();
    runs.sort_unstable();
    let runs = runs
        .iter()
        .map(|(run, why)| json!({"run": run, "why": why}));
    json!({"refused": {"runs_at_work": {"runs": runs.collect::<Vec<_>>()}}})
}

#[test]
fn whoever_types_the_code_of_a_terminal_reads_the_commands_of_its_machine() {
    let lab = lab(true);
    with_the_command(&lab);
    let (_listener, code) = taking_commands(&lab);
    let groups: Vec<_> = code.split('-').map(str::len).collect();
    assert_eq!(groups, [4; 4], "{code}");
    let browser = browser(&lab);
    let listens = &control(&browser)["listeners"][0];
    assert_eq!(listens["takes_commands"], true, "{listens}");

    // What needs no code is changed as on any machine, and the commands are told with it.
    let draft = |wanted: &mut Value| wanted["pull_request"]["draft"] = json!(true);
    let changed = answer(&browser, &wish(&browser, "draft-1", draft));
    assert!(changed["stands"].is_object(), "{changed}");
    let page = Page::typed(&browser, &code);
    let told = page.reads();
    let stands = &told["commands"]["stands"];
    let checks = json!({"rows": [{"name": "ledger", "command": COMMAND}]});
    assert_eq!(stands["checks"], checks, "{told}");
    assert_eq!(stands["copy"], json!({"rows": ["config/local.toml"]}));
    assert_eq!(stands["made"], json!(["draft-1"]), "{told}");

    fs::write(settings(&lab), "[run]\nsecret = 'example'\n").unwrap();
    assert_eq!(page.reads(), json!({"commands": {"closed": "unusable"}}));
    fs::remove_file(settings(&lab)).unwrap();
    assert_eq!(page.reads(), json!({"commands": {"closed": "no_file"}}));
}

#[test]
fn what_a_machine_does_not_understand_it_says_under_the_seal_and_leaves_its_file_alone() {
    let lab = lab(true);
    let before = fs::read_to_string(settings(&lab)).unwrap();
    let (_listener, code) = taking_commands(&lab);
    let browser = browser(&lab);
    let page = Page::typed(&browser, &code);
    assert_eq!(page.asks("What do you run?"), "not_understood");
    assert_eq!(fs::read_to_string(settings(&lab)).unwrap(), before);
}

#[test]
fn an_ask_that_is_given_twice_gets_the_answer_it_got_and_nothing_is_done_for_it_again() {
    let lab = lab(true);
    with_the_command(&lab);
    let (_listener, code) = taking_commands(&lab);
    let browser = browser(&lab);
    let page = Page::typed(&browser, &code);
    let (number, ask) = page.sealed(r#"{"about":"commands","want":"read"}"#);
    let first = page.opened(&number, &answer(&browser, &ask));
    assert!(first["commands"]["stands"].is_object(), "{first}");
    // Were the file read again, the answer would be that there is none.
    fs::remove_file(settings(&lab)).unwrap();
    let again = answer(&browser, &ask);
    assert_eq!(page.opened(&number, &again), first);
}

#[test]
fn a_change_that_a_page_gave_up_is_not_made_when_it_comes_later() {
    let lab = lab(true);
    with_the_command(&lab);
    let (_listener, code) = taking_commands(&lab);
    let browser = browser(&lab);
    let page = Page::typed(&browser, &code);
    let says = || fs::read_to_string(settings(&lab)).unwrap();
    let before = says();
    let seen = page.reads()["commands"]["stands"]["digest"].clone();
    let change = |key: &str| {
        let wanted = json!({"checks": [{"was": 0, "name": "ledger", "command": "true"}]});
        let ask = json!({
            "about": "commands", "want": "change", "key": key, "seen": seen, "wanted": wanted,
        });
        ask.to_string()
    };
    let giving_up = |key: &str| {
        let ask = json!({"about": "commands", "want": "read", "gives_up": key});
        page.asks(&ask.to_string())["commands"]["stands"]["made"].clone()
    };

    // Whoever carries what the page sends keeps the change back until the page waits for it no more.
    let (_, late) = page.sealed(&change("late-1"));
    assert_eq!(giving_up("late-1"), json!([]));
    assert_eq!(answer(&browser, &late), "not_opened");
    assert_eq!(says(), before);

    let told = page.asks(&change("next-1"));
    assert!(told["commands"]["stands"].is_object(), "{told}");
    let after = before.replace(&format!("'{COMMAND}'"), "\"true\"");
    assert_eq!(says(), after);
    // One that was made before the page gave it up stays, and the page is told that it was.
    assert_eq!(giving_up("next-1"), json!(["next-1"]));
    assert_eq!(says(), after);
}

#[test]
fn a_page_with_another_code_opens_nothing_and_the_terminal_shows_the_right_one_once() {
    let lab = lab(true);
    let (listener, code) = taking_commands(&lab);
    let browser = browser(&lab);
    let other = Code::draw(&SystemRandom::new()).unwrap();
    let page = Page::with(&browser, &other);
    for _ in 0..2 {
        let (_, ask) = page.sealed(r#"{"about":"commands","want":"read"}"#);
        assert_eq!(answer(&browser, &ask), "not_opened");
    }
    let (_, printed) = listener.interrupt();
    let told: Vec<_> = printed
        .lines()
        .filter(|line| line.contains("did not open"))
        .collect();
    assert_eq!(told.len(), 1, "{printed}");
    assert!(told[0].contains(&code), "{printed}");
}

#[test]
fn a_machine_whose_terminal_nobody_sees_takes_no_commands_and_does_not_begin_to_listen() {
    let lab = lab(true);
    let before = lab.server.requests();
    let listener = Listener::begin(&lab, &["--commands-from-browser"]);
    let (code, printed, errors) = listener.ended();
    assert_eq!((code, printed.as_str()), (Some(2), ""), "{errors}");
    assert!(errors.contains("in a terminal"), "{errors}");
    assert_eq!(lab.server.requests(), before);
}

/// Says to the server that the checkout of the page listens, as every program can that has the token
/// of its member. What the member asks of it.
fn given_to_another(lab: &Lab, checkout: &str) -> Vec<SetupWant> {
    let client = Client::new(
        ServerUrl::parse(&lab.server.url()).unwrap(),
        Token::parse(&lab.alice.token).unwrap(),
        ClientOptions::default(),
    )
    .unwrap();
    let listening = ListenRequest {
        machine: RunMachine {
            id: MachineId::from_bits(7),
            host: "elsewhere".parse().unwrap(),
        },
        repository: "api".parse().unwrap(),
        room: 0,
        resting: RestingRuns::new([].into()).unwrap(),
        lacks: [].into(),
        agents: None,
        pipelines: None,
        shows_setup: true,
        takes_commands: true,
        names_files: true,
        begins_from: false,
    };
    let checkout = CheckoutToken::parse(checkout).unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let given = runtime.block_on(client.listen_for_runs(&checkout, &listening));
    let asks = given.unwrap().setup_asks.into_iter();
    asks.map(|ask| ask.want).collect()
}

#[test]
fn a_program_with_the_token_of_a_member_and_no_code_gets_neither_the_code_nor_a_command() {
    let lab = lab(true);
    with_the_command(&lab);
    let (listener, code) = taking_commands(&lab);
    let browser = browser(&lab);
    let page = Page::typed(&browser, &code);
    let (number, ask) = page.sealed(r#"{"about":"commands","want":"read"}"#);
    let path = asks(&browser);
    let checkout = path.split('/').nth(4).unwrap().to_owned();
    let signal = |name: &str| {
        let pid = listener.child.id().to_string();
        let sent = Command::new("kill").args([name, &pid]).status();
        assert!(sent.unwrap().success());
    };

    // The machine answers nothing while the other program asks what there is to do for it.
    signal("-STOP");
    let asked = browser.change(&path, &ask).unwrap();
    let given = given_to_another(&lab, &checkout);
    signal("-CONT");
    let [SetupWant::Sealed { sealed }] = given.as_slice() else {
        panic!("{given:?}");
    };
    let elsewhere = lab.server.browser(&lab.alice).unwrap();
    let mut told = Value::Null;
    until("the machine answers", || {
        told = elsewhere.read(&format!("{path}/{}", asked["ask"])).unwrap();
        !told["answer"].is_null()
    });

    let got = [ask["sealed"].as_str().unwrap(), &told.to_string()].concat();
    assert_eq!(ask["sealed"], sealed.as_str());
    for secret in [code.as_str(), &code.replace('-', ""), "blue-heron"] {
        assert!(!got.contains(secret), "{secret}: {got}");
    }
    // They are in it all the same, for whoever has the code.
    let opened = page.opened(&number, &told["answer"]).to_string();
    assert!(opened.contains(COMMAND), "{opened}");
}

/// The files under `dir` that hold one of the `words`.
fn holding(dir: &std::path::Path, words: &[&str]) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in fs::read_dir(dir).unwrap().flatten() {
        let kind = entry.file_type().unwrap();
        if kind.is_dir() {
            found.extend(holding(&entry.path(), words));
        } else if kind.is_file() {
            let holds = text(&fs::read(entry.path()).unwrap_or_default());
            if words.iter().any(|word| holds.contains(word)) {
                found.push(entry.path());
            }
        }
    }
    found
}

#[test]
fn no_process_that_a_machine_starts_and_no_file_it_writes_has_its_code() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    let (_, item) = new_item(&lab, 246);
    // Whatever asks for git leaves how it was started and what it was given.
    let started = lab.bin.join("started");
    let leaves = format!(
        "{{ ps -ww -o args= -p $PPID; env; }} >> '{}'\n",
        started.display()
    );
    before_git(&lab, &leaves);
    let (mut listener, code) = taking_commands(&lab);
    ask_to_start(&browser(&lab), item, &[]);
    let key = listener.started(item);
    until("the pull request is open", || {
        stands(&lab, item, &key) == Some(RunState::WaitingForPerson)
    });

    let left = fs::read_to_string(&started).unwrap();
    assert!(left.contains(&format!(" run {item} ")), "{left}");
    assert!(left.contains("YW_STATE_DIR="), "{left}");
    assert!(lab.bin.join("implement-args-1").exists());
    let words = [code.as_str(), &code.replace('-', "")];
    assert_eq!(holding(lab.root.path(), &words), Vec::<PathBuf>::new());
}
