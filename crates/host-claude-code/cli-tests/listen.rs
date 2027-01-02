//! `yw run listen`: what a member asks for in the browser, carried out on the machine that listens.

use std::io::Write as _;
use std::process::Child;
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;

use nix::pty::openpty;
use serde_json::json;
use tokio::runtime::Builder;
use yw_client::api::{ListenRequest, RunOrdersGiven};
use yw_client::checkout::Checkout;
use yw_client::credentials::CredentialKey;
use yw_client::private_file::{self, Principal};
use yw_client::server_url::ServerUrl;
use yw_client::state::StateDir;
use yw_client::token::Token;
use yw_client::{Client, ClientOptions};
use yw_domain::member::Role;
use yw_domain::run::RunState;
use yw_domain::run::listener::{RestingRuns, RunMachine};
use yw_domain::run::pipeline::AnswerOnly;
use yw_domain::session::CheckoutToken;
use yw_test_server::Browser;

use super::checks::append;
use super::extension_checks::lacks_its_judge;
use super::pipelines::answered::{researching, without_a_remote};
use super::*;

#[path = "asked_to_end.rs"]
mod asked_to_end;
#[path = "candidates.rs"]
mod candidates;
#[path = "candidates_checked.rs"]
mod candidates_checked;
#[path = "candidates_published.rs"]
mod candidates_published;
#[path = "named_files.rs"]
mod named_files;
#[path = "opened_trees.rs"]
mod opened_trees;
#[path = "outputs.rs"]
mod outputs;
#[path = "pipeline_orders.rs"]
mod pipeline_orders;
#[path = "setups.rs"]
mod setups;
#[path = "started_as_chosen.rs"]
mod started_as_chosen;
#[path = "started_beside_others.rs"]
mod started_beside_others;
#[path = "started_from_pull.rs"]
mod started_from_pull;
#[path = "started_from_run.rs"]
mod started_from_run;
#[path = "starts.rs"]
mod starts;

/// How long anything a test waits for may take.
const PATIENCE: Duration = Duration::from_secs(90);

fn until(what: &str, mut holds: impl FnMut() -> bool) {
    let deadline = Instant::now() + PATIENCE;
    while !holds() {
        assert!(Instant::now() < deadline, "never: {what}");
        thread::sleep(Duration::from_millis(50));
    }
}

/// Ends, with the test, every process its runs left at work.
struct Ends<'l>(&'l Lab);

impl Drop for Ends<'_> {
    fn drop(&mut self) {
        let signal = |name: &str, pids: &[String]| {
            for pid in pids {
                let _ = Command::new("kill").args([name, pid]).output();
            }
        };
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let left = processes(self.0);
            if left.is_empty() {
                break;
            }
            let last = Instant::now() >= deadline;
            signal(if last { "-KILL" } else { "-TERM" }, &left);
            if last {
                break;
            }
            thread::sleep(Duration::from_millis(100));
        }
        if let Ok(agent) = fs::read_to_string(self.0.bin.join("agent")) {
            signal("-KILL", &[agent.trim().to_owned()]);
        }
    }
}

/// The processes at the work of this lab's runs, and those that carry out its orders.
fn processes(lab: &Lab) -> Vec<String> {
    let drivers = runs(lab)
        .into_iter()
        .filter_map(|run| fs::read_to_string(run.join("driver")).ok())
        .map(|pid| pid.trim().to_owned())
        .filter(|pid| !pid.is_empty())
        .filter(|pid| {
            let asked = Command::new("kill").args(["-0", pid]).output();
            asked.is_ok_and(|asked| asked.status.success())
        });
    let state = lab.root.path().join("alice/state");
    let named = Command::new("pgrep").arg("-f").arg(state).output();
    let named = named.map(|named| text(&named.stdout)).unwrap_or_default();
    drivers
        .chain(named.lines().map(str::to_owned))
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect()
}

/// The entries of every project's directory under `state/<kind>`.
fn kept(lab: &Lab, kind: &str) -> Vec<PathBuf> {
    let projects = fs::read_dir(lab.root.path().join("alice/state").join(kind));
    projects
        .into_iter()
        .flatten()
        .flatten()
        .flat_map(|project| fs::read_dir(project.path()).into_iter().flatten().flatten())
        .map(|entry| entry.path())
        .collect()
}

fn runs(lab: &Lab) -> Vec<PathBuf> {
    kept(lab, "runs")
}

fn state_of(lab: &Lab, key: &str) -> Value {
    let record: Value = serde_json::from_slice(&fs::read(lab.journal(key)).unwrap()).unwrap();
    record["progress"]["run"]["state"].clone()
}

/// Where the server says the run stands, for its owner.
fn stands(lab: &Lab, item: u64, key: &str) -> Option<yw_domain::run::RunState> {
    let run = lab.server.reported_run(&lab.alice, item, key).ok()?;
    Some(run.standing.state)
}

struct Listener {
    child: Child,
    printed: Arc<Mutex<String>>,
    reads: Option<thread::JoinHandle<()>>,
}

impl Listener {
    /// Starts to listen in the checkout, and waits until it does.
    fn start(lab: &Lab, options: &[&str]) -> Self {
        let mut listener = Self::begin(lab, options);
        listener.says("Listening on ");
        listener
    }

    /// Starts to listen as a person does who looks at its terminal, where `variables` are set, and waits until
    /// it does.
    fn at_a_terminal(lab: &Lab, options: &[&str], variables: &[(&str, &str)]) -> Self {
        let mut listener = Self::begin_at_a_terminal(lab, options, variables);
        listener.says("Listening on ");
        listener
    }

    /// Starts the command that listens at a terminal, which may refuse to.
    fn begin_at_a_terminal(lab: &Lab, options: &[&str], variables: &[(&str, &str)]) -> Self {
        let terminal = openpty(None, None).unwrap();
        // A copy of its own is closed in every process that is started from here on.
        let shows = fs::File::from(terminal.master.try_clone().unwrap());
        let mut child = Self::process(lab, options);
        child.envs(variables.iter().copied());
        let child = child.stdout(terminal.slave).spawn().unwrap();
        drop(terminal.master);
        Self::reading(child, shows)
    }

    /// Starts the command that listens, which may refuse to.
    fn begin(lab: &Lab, options: &[&str]) -> Self {
        let mut child = Self::process(lab, options)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let out = child.stdout.take().unwrap();
        Self::reading(child, out)
    }

    fn process(lab: &Lab, options: &[&str]) -> Command {
        let args = [&["run", "listen"][..], options].concat();
        let mut process = lab.process(&args);
        process.stdin(Stdio::null()).stderr(Stdio::piped());
        process
    }

    /// The listener `child`, whose lines come `out`.
    fn reading(child: Child, out: impl Read + Send + 'static) -> Self {
        let printed = Arc::new(Mutex::new(String::new()));
        let reads = thread::spawn({
            let printed = Arc::clone(&printed);
            move || {
                for line in BufReader::new(out).lines().map_while(Result::ok) {
                    printed.lock().unwrap().push_str(&format!("{line}\n"));
                }
            }
        });
        Self {
            child,
            printed,
            reads: Some(reads),
        }
    }

    fn printed(&self) -> MutexGuard<'_, String> {
        self.printed.lock().unwrap()
    }

    /// Waits for a line that holds `words`, and answers it.
    fn says(&mut self, words: &str) -> String {
        let deadline = Instant::now() + PATIENCE;
        loop {
            if let Some(line) = self.printed().lines().find(|line| line.contains(words)) {
                return line.to_owned();
            }
            if let Some(status) = self.child.try_wait().unwrap() {
                let mut why = String::new();
                self.child
                    .stderr
                    .take()
                    .unwrap()
                    .read_to_string(&mut why)
                    .unwrap();
                panic!("ended with {status}: {}{why}", self.printed());
            }
            assert!(
                Instant::now() < deadline,
                "never said {words:?}: {}",
                self.printed()
            );
            thread::sleep(Duration::from_millis(50));
        }
    }

    /// The run of the line that says one was started for the item.
    fn started(&mut self, item: u64) -> String {
        let line = self.says(&format!("#{item}: run r-"));
        assert!(line.ends_with(" started."), "{line}");
        line.split_whitespace().nth(2).unwrap().to_owned()
    }

    fn signal(&self, name: &str) {
        let pid = self.child.id().to_string();
        let sent = Command::new("kill").args([name, &pid]).status();
        assert!(sent.unwrap().success());
    }

    /// Ends it as a crash or a power cut would.
    fn crash(mut self) {
        self.child.kill().unwrap();
        self.child.wait().unwrap();
    }

    /// Presses Ctrl-C and waits for the end: how it ended and what it printed.
    fn interrupt(self) -> (Option<i32>, String) {
        let pid = self.child.id().to_string();
        assert!(
            Command::new("kill")
                .args(["-INT", &pid])
                .status()
                .unwrap()
                .success()
        );
        let (code, printed, _) = self.ended();
        (code, printed)
    }

    /// Waits for the end: the exit code, and what it printed on either stream.
    fn ended(mut self) -> (Option<i32>, String, String) {
        let deadline = Instant::now() + PATIENCE;
        let status = loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                break status;
            }
            assert!(Instant::now() < deadline, "it goes on listening");
            thread::sleep(Duration::from_millis(50));
        };
        self.reads.take().unwrap().join().unwrap();
        let mut errors = String::new();
        let mut stream = self.child.stderr.take().unwrap();
        stream.read_to_string(&mut errors).unwrap();
        let printed = self.printed().clone();
        (status.code(), printed, errors)
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn browser(lab: &Lab) -> Browser {
    lab.server.browser(&lab.alice).unwrap()
}

/// What the machine that listens answers when this is asked of the run `key`.
fn asked_of(browser: &Browser, key: &str, ask: &Value) -> Value {
    let path = format!("/ui/api/runs/{key}/asks");
    let asked = browser.change(&path, ask).unwrap();
    let path = format!("{path}/{}", asked["ask"]);
    let mut answer = Value::Null;
    until("the machine answers", || {
        answer = browser.read(&path).unwrap()["answer"].clone();
        !answer.is_null()
    });
    answer
}

/// Says to the server that the one checkout that listens does so on `machine`, as every program can that has
/// the token of its member. What there is to do for it.
fn said_to_listen(lab: &Lab, browser: &Browser, machine: RunMachine) -> RunOrdersGiven {
    let client = Client::new(
        ServerUrl::parse(&lab.server.url()).unwrap(),
        Token::parse(&lab.alice.token).unwrap(),
        ClientOptions::default(),
    )
    .unwrap();
    let listening = ListenRequest {
        machine,
        repository: "api".parse().unwrap(),
        room: 0,
        resting: RestingRuns::new([].into()).unwrap(),
        lacks: [].into(),
        agents: None,
        pipelines: None,
        answer_only: AnswerOnly::default(),
        shows_setup: true,
        takes_commands: true,
        names_files: true,
        begins_from: true,
        ends_and_checks: true,
        keeps_candidates: false,
    };
    let checkout = control(browser)["listeners"][0]["listener"].clone();
    let checkout = CheckoutToken::parse(checkout.as_str().unwrap()).unwrap();
    let runtime = Builder::new_current_thread().enable_all().build().unwrap();
    let given = runtime.block_on(client.listen_for_runs(&checkout, &listening));
    given.unwrap()
}

/// The first answer about `of` that is not that it is `under_way`.
fn comes_to(browser: &Browser, key: &str, ask: &Value, of: &str, under_way: &str) -> Value {
    let mut answer = Value::Null;
    until("the machine is done", || {
        answer = asked_of(browser, key, ask)[of].clone();
        answer["standing"] != under_way
    });
    answer
}

fn control(browser: &Browser) -> Value {
    browser.read("/ui/api/run-control").unwrap()
}

/// A run of the item with "My agents", in the one checkout that listens, as the board asks for it.
fn start_of(browser: &Browser, item: u64, areas: &[&str]) -> Value {
    let control = control(browser);
    let listeners = control["listeners"].as_array().unwrap();
    assert_eq!(listeners.len(), 1, "{control}");
    let read = browser.read(&format!("/ui/api/kanban/items/{item}"));
    json!({
        "kind": "start", "item": item, "areas": areas, "listener": listeners[0]["listener"],
        "seen": read.unwrap()["digest"],
    })
}

/// Asks for such a run. The order's id.
fn ask_to_start(browser: &Browser, item: u64, areas: &[&str]) -> u64 {
    ask(browser, &start_of(browser, item, areas))
}

fn ask(browser: &Browser, order: &Value) -> u64 {
    let placed = browser.change("/ui/api/run-orders", order).unwrap();
    placed["order"]["id"].as_u64().unwrap()
}

/// The item's card on the board.
fn card(browser: &Browser, item: u64) -> Value {
    let board = browser.read("/ui/api/kanban").unwrap();
    let cards = board["cards"].as_array().unwrap();
    let card = cards.iter().find(|card| card["id"] == item);
    card.unwrap().clone()
}

/// A new item, by its reference and its id.
fn new_item(lab: &Lab, number: u32) -> (String, u64) {
    let reference = lab.item(number, "Skip refunds of zero");
    let id = lab.item_json(&reference)["item"]["id"].as_u64().unwrap();
    (reference, id)
}

/// A run started in the terminal whose agent works on until it is ended: its key.
fn at_work(lab: &Lab, item: &str) -> String {
    at_work_by(lab, &["run", item])
}

/// The same of a run that the command of these arguments starts.
fn at_work_by(lab: &Lab, args: &[&str]) -> String {
    fs::write(lab.bin.join("hang-implement"), "").unwrap();
    let mut run = lab
        .process(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut line = String::new();
    let out = run.stdout.take().unwrap();
    BufReader::new(out).read_line(&mut line).unwrap();
    // Whoever started it waits for its end, so that no process of it stays behind as a dead one.
    thread::spawn(move || run.wait());
    until("the agent works", || lab.bin.join("agent").exists());
    Lab::key_in(&line)
}

/// Commits `notes.md` with this text on the branch `release/2`, here and at the remote.
fn released(lab: &Lab, notes: &str) {
    write(&lab.api, "notes.md", notes);
    let remote = lab.remote();
    for args in [
        &["checkout", "-q", "-B", "release/2"][..],
        &["add", "notes.md"],
        &["commit", "-q", "-m", "notes"],
        &["push", "-q", remote.to_str().unwrap(), "release/2"],
    ] {
        git(&lab.api, args);
    }
}

#[test]
fn a_run_asked_for_from_another_branch_works_from_it_proposes_to_it_and_stays_with_it() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    let (reference, item) = new_item(&lab, 211);
    released(&lab, "One\n");
    git(&lab.api, &["checkout", "-q", "main"]);
    let mut listener = Listener::start(&lab, &[]);
    let browser = browser(&lab);
    let mut order = start_of(&browser, item, &[]);
    order["base"] = json!("release/2");
    ask(&browser, &order);
    let key = listener.started(item);
    until("the pull request is open", || {
        stands(&lab, item, &key) == Some(yw_domain::run::RunState::WaitingForPerson)
    });
    let opened = fs::read_to_string(lab.bin.join("opened")).unwrap();
    assert_eq!(opened, "release/2 ready");
    let notes = || {
        let file = format!("{}:notes.md", lab.branch(&reference));
        git(&lab.remote(), &["show", &file])
    };
    assert_eq!(notes(), "One\n");

    git(&lab.api, &["checkout", "-q", "release/2"]);
    released(&lab, "Two\n");
    git(&lab.api, &["checkout", "-q", "main"]);
    let driver = lab.journal(&key).with_file_name("driver");
    until("the process of the run ended", || {
        fs::File::open(&driver).unwrap().try_lock_shared().is_ok()
    });
    let brought = lab.yw(&["run", "bring-in-base", &key]);
    assert!(brought.status.success(), "{}", text(&brought.stderr));
    assert_eq!(notes(), "Two\n");
}

#[test]
fn a_machine_tells_its_profiles_and_a_run_asked_for_with_one_works_with_its_agents() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    append(
        &lab,
        "[run.profiles.quick.implementer_profile]\nmodel = 'example-quick'\n[run.profiles.odd]\nimplementer = '/srv/alice/agent'\n\
         [run.profiles.with_docs.implementer_profile]\ntool_servers = ['docs']\n\
         [[run.tool_servers]]\nname = 'docs'\nurl = 'https://tools.example.com/mcp'\n\
         headers = { Authorization = 'DOCS_KEY' }\n",
    );
    let (_, item) = new_item(&lab, 212);
    let mut listener = Listener::start(&lab, &[]);
    let browser = browser(&lab);
    let mut order = start_of(&browser, item, &[]);
    let told = control(&browser)["listeners"][0]["agents"].clone();
    let model = |at: usize| (&told[at]["profile"], &told[at]["implementer"]["model"]);
    assert_eq!(model(0), (&Value::Null, &Value::Null));
    assert_eq!(told[0]["implementer"]["program"], "Claude Code");
    assert_eq!(model(1), (&json!("odd"), &Value::Null));
    let why = told[1]["why"].as_str().unwrap();
    assert!(why.contains("a program yw does not run"), "{why}");
    assert!(!why.contains("alice"), "{why}");
    assert_eq!(model(2), (&json!("quick"), &json!("example-quick")));
    assert_eq!(model(3), (&json!("with_docs"), &Value::Null));
    let why = told[3]["why"].as_str().unwrap();
    assert!(why.contains("tool server docs"), "{why}");
    assert!(!why.contains("DOCS_KEY"), "{why}");

    order["profile"] = json!("quick");
    ask(&browser, &order);
    let key = listener.started(item);
    until("the pull request is open", || {
        stands(&lab, item, &key) == Some(yw_domain::run::RunState::WaitingForPerson)
    });
    let args = fs::read_to_string(lab.bin.join("implement-args-1")).unwrap();
    assert!(args.contains("--model example-quick"), "{args}");
}

#[test]
fn a_machine_that_has_the_agents_of_a_profile_alone_listens_and_says_why_the_usual_ones_are_out() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    let settings = lab.api.join(".git/yw/run.toml");
    let usual = fs::read_to_string(&settings).unwrap();
    let missing = usual.replace("implementer = \"claude-code\"", "implementer = \"nobody\"");
    assert_ne!(missing, usual);
    let quick = "[run.profiles.quick]\nimplementer = 'claude-code'\n";
    fs::write(&settings, format!("{missing}\n{quick}")).unwrap();
    let _listener = Listener::start(&lab, &[]);
    let told = control(&browser(&lab))["listeners"][0]["agents"].clone();
    assert!(told[0]["why"].is_string(), "{told}");
    assert_eq!(told[1]["profile"], "quick");
    assert_eq!(told[1]["why"], Value::Null);
}

#[test]
fn run_settings_that_break_while_a_machine_listens_leave_it_no_agents_to_offer_until_they_are_mended()
 {
    let lab = lab(true);
    let _ends = Ends(&lab);
    let settings = lab.api.join(".git/yw/run.toml");
    let sound = fs::read_to_string(&settings).unwrap();
    let mut listener = Listener::start(&lab, &[]);
    let browser = browser(&lab);
    let agents = || control(&browser)["listeners"][0]["agents"].clone();
    assert_eq!(agents()[0]["why"], Value::Null);

    fs::write(&settings, format!("{sound}\nsecret = 'example'\n")).unwrap();
    let said = listener.says("No run can be started from the board");
    assert!(said.contains("run.toml"), "{said}");
    until("the board knows", || agents()[0]["why"].is_string());
    let why = agents()[0]["why"].as_str().unwrap().to_owned();
    assert!(!why.contains("secret") && !why.contains(".git"), "{why}");

    fs::write(&settings, sound).unwrap();
    listener.says("The run settings can be used now");
    until("the board knows", || agents()[0]["why"] == Value::Null);
}

#[test]
fn a_machine_whose_gh_is_not_signed_in_says_so_until_it_is() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    let signed_out = lab.bin.join("signed-out");
    fs::write(&signed_out, "").unwrap();
    let mut listener = Listener::start(&lab, &[]);
    listener.says("gh is not signed in here");
    let browser = browser(&lab);
    let lacks = || control(&browser)["listeners"][0]["lacks"].clone();
    assert_eq!(lacks(), json!(["forge_sign_in"]));
    fs::remove_file(signed_out).unwrap();
    let signed_in = Instant::now();
    until("the board knows", || lacks() == json!([]));
    assert!(
        signed_in.elapsed() < Duration::from_secs(40),
        "the person waits for it with the form open"
    );
    listener.says("gh is signed in here now");
}

#[test]
fn an_item_asked_for_in_the_browser_is_run_here_once_though_an_answer_to_the_machine_is_lost() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    let (_, item) = new_item(&lab, 201);
    // The server counts on a listener it has not heard end, so the next one finds the order.
    Listener::start(&lab, &[]).crash();
    let browser = browser(&lab);
    let order = ask_to_start(&browser, item, &["api:billing"]);
    let taken = format!("/v1/run-orders/{order}/take");
    lab.server.refuse_response_once("POST", &taken);

    let mut listener = Listener::start(&lab, &[]);
    let key = listener.started(item);
    assert!(lab.server.requests_to(&taken) > 1);
    until("the pull request is open", || {
        stands(&lab, item, &key) == Some(yw_domain::run::RunState::WaitingForPerson)
    });
    let shown = card(&browser, item);
    assert_eq!(shown["run"]["run"], key, "{shown}");
    assert_eq!(shown["areas"][0]["full"], "api:billing", "{shown}");
    assert_eq!(control(&browser)["orders"], json!([]));
    assert_eq!((lab.calls("implement"), runs(&lab).len()), (1, 1));
    assert!(kept(&lab, "run-orders").is_empty());
}

#[test]
fn a_listener_that_died_with_a_run_begun_has_the_next_one_answer_for_it_and_begin_no_other() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    fs::write(lab.bin.join("hang-implement"), "").unwrap();
    let (_, item) = new_item(&lab, 202);
    let listener = Listener::start(&lab, &[]);
    let browser = browser(&lab);
    let order = ask_to_start(&browser, item, &[]);
    // The listener marks the order as started before there is a process; the process itself locks it.
    until("the order's process is there", || {
        kept(&lab, "run-orders")
            .iter()
            .any(|dir| dir.join("lock").exists())
    });
    listener.crash();
    // The process outlives whoever began it, and works on.
    until("the agent works", || lab.bin.join("agent").exists());
    assert_eq!(control(&browser)["orders"][0]["id"], order);

    let mut next = Listener::start(&lab, &[]);
    let key = next.started(item);
    assert_eq!(control(&browser)["orders"], json!([]));
    assert_eq!((lab.calls("implement"), runs(&lab).len()), (1, 1));
    assert!(runs(&lab)[0].ends_with(&key));
}

#[test]
fn an_order_that_came_to_nothing_with_its_listener_is_answered_for_and_begun_by_nobody() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    let (_, killed) = new_item(&lab, 213);
    let (_, lost) = new_item(&lab, 214);
    let hangs = lab.bin.join("hang-git");
    let hang = format!("if [ -f '{}' ]; then exec sleep 60; fi\n", hangs.display());
    before_git(&lab, &hang);
    let listener = Listener::start(&lab, &[]);
    fs::write(&hangs, "").unwrap();
    let browser = browser(&lab);
    ask_to_start(&browser, killed, &[]);
    let of_lost = ask_to_start(&browser, lost, &[]);
    until("both processes are at their first program", || {
        let orders = kept(&lab, "run-orders");
        orders.len() == 2 && orders.iter().all(|dir| dir.join("lock").exists())
    });
    listener.crash();
    let mut left = kept(&lab, "run-orders");
    until("the processes are gone", || {
        for pid in processes(&lab) {
            // Each has a process group of its own, with what it started.
            let _ = Command::new("kill")
                .args(["-KILL", "--", &format!("-{pid}")])
                .output();
        }
        processes(&lab).is_empty()
    });
    left.retain(|dir| dir.ends_with(of_lost.to_string()));
    fs::remove_dir_all(&left[0]).unwrap();
    fs::remove_file(&hangs).unwrap();

    let mut next = Listener::start(&lab, &[]);
    assert_eq!(
        next.says(&format!("#{lost}: ")),
        format!("#{lost}: not started: yw run listen ended before it started it.")
    );
    let line = next.says(&format!("#{killed}: "));
    let (_, output) = line.split_once("what it printed is in ").unwrap();
    let (output, _) = output.split_once(',').unwrap();
    assert!(lab.root.path().join("alice/state").join(output).is_file());
    let orders = control(&browser)["orders"].clone();
    let refused = |order: &&Value| order["standing"] == "refused";
    let refused = orders.as_array().unwrap().iter().filter(refused).count();
    assert_eq!(refused, 2, "{orders}");
    assert!(runs(&lab).is_empty());
}

#[test]
fn an_order_the_server_gives_no_decision_on_keeps_no_other_waiting() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    let (_, stuck) = new_item(&lab, 216);
    let (_, other) = new_item(&lab, 217);
    Listener::start(&lab, &[]).crash();
    let browser = browser(&lab);
    let order = ask_to_start(&browser, stuck, &[]);
    ask_to_start(&browser, other, &[]);
    // More often than a listener asks while a test waits.
    for _ in 0..1_000 {
        lab.server
            .refuse_once("POST", &format!("/v1/run-orders/{order}/take"));
    }

    Listener::start(&lab, &[]).started(other);
    let left = &control(&browser)["orders"][0];
    assert_eq!(
        (&left["id"], &left["standing"]),
        (&json!(order), &json!("waiting"))
    );
}

#[test]
fn a_full_machine_leaves_a_new_run_waiting_and_stops_one_at_once() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    let (first, first_id) = new_item(&lab, 203);
    let (_, second) = new_item(&lab, 204);
    let key = at_work(&lab, &first);
    let mut listener = Listener::start(&lab, &["--at-once", "1"]);
    let browser = browser(&lab);
    assert_eq!(control(&browser)["listeners"][0]["room"], 0);
    let waits = ask_to_start(&browser, second, &[]);
    let heard = |lab: &Lab| {
        let log = lab.server.request_paths();
        let told = |path: &&String| path.starts_with("/v1/run-listeners/");
        log.iter().filter(told).count()
    };
    let before = heard(&lab);
    until("the machine is told of the order", || {
        heard(&lab) > before + 1
    });
    assert_eq!(control(&browser)["orders"][0]["standing"], "waiting");
    assert_eq!(control(&browser)["orders"][0]["id"], waits);
    assert_eq!(runs(&lab).len(), 1);

    ask(&browser, &json!({"kind": "stop", "run": key}));
    assert_eq!(
        listener.says(&format!("run {key}")),
        format!("#{first_id}: run {key} stopped.")
    );
    assert!(!agent_runs(&lab));
    let stopped = card(&browser, first_id);
    assert_eq!(stopped["claim"], Value::Null, "{stopped}");
    assert_eq!(stopped["column"], "ready", "{stopped}");
    listener.started(second);
}

#[test]
fn a_run_nobody_drives_is_said_to_rest_and_goes_on_where_it_stopped_when_asked() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    let (item, id) = new_item(&lab, 205);
    fs::write(lab.bin.join("crash-check"), "").unwrap();
    let key = Lab::key(&lab.yw(&["run", &item]));
    let mut listener = Listener::start(&lab, &[]);
    let browser = browser(&lab);
    assert_eq!(control(&browser)["listeners"][0]["resting"], json!([key]));

    ask(&browser, &json!({"kind": "resume", "run": key}));
    assert_eq!(
        listener.says(&format!("run {key}")),
        format!("#{id}: run {key} goes on.")
    );
    until("the pull request is open", || {
        stands(&lab, id, &key) == Some(yw_domain::run::RunState::WaitingForPerson)
    });
    assert_eq!((lab.calls("implement"), lab.creates()), (1, 1));
}

#[test]
fn a_run_that_has_yet_to_hand_its_item_over_goes_on_from_the_browser_and_only_then_is_over() {
    let lab = researching();
    let _ends = Ends(&lab);
    let (item, id) = new_item(&lab, 208);
    let holds = format!("/v1/items/{id}/holds");
    lab.server.refuse_once("POST", &holds);
    let ran = lab.yw(&["run", &item, "--pipeline", "research"]);
    assert!(!ran.status.success(), "{}", text(&ran.stdout));
    let key = Lab::key(&ran);
    let mut listener = Listener::start(&lab, &[]);
    let browser = browser(&lab);
    assert_eq!(control(&browser)["listeners"][0]["resting"], json!([key]));
    assert_eq!(stands(&lab, id, &key), Some(RunState::Implementing));

    ask(&browser, &json!({"kind": "resume", "run": key}));
    assert_eq!(
        listener.says(&format!("run {key}")),
        format!("#{id}: run {key} goes on.")
    );
    until("the run is over", || {
        stands(&lab, id, &key) == Some(RunState::Answered)
    });
    let card = card(&browser, id);
    assert_eq!(card["claim"], Value::Null, "{card}");
    assert_eq!(
        (&card["column"], &card["run"]["state"]),
        (&json!("needs_you"), &json!("answered")),
        "{card}"
    );
    until("the machine has nothing more to go on with", || {
        control(&browser)["listeners"][0]["resting"] == json!([])
    });
}

#[test]
fn an_answer_given_in_the_browser_has_the_run_go_on_and_no_process_waits_for_the_next_one() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    let (item, id) = new_item(&lab, 206);
    fs::write(lab.bin.join("ask-implement"), "").unwrap();
    // The question does not reach the server when it is asked, so the listener puts it on the item.
    let notes = format!("/v1/items/{id}/notes");
    lab.server.refuse_once("POST", &notes);
    let asked = lab.yw(&["run", &item]);
    assert!(asked.status.success(), "{}", text(&asked.stderr));
    let key = Lab::key(&asked);
    let mut listener = Listener::start(&lab, &[]);
    listener.says("its question is on the item now.");
    fs::write(lab.bin.join("ask-implement"), "").unwrap();

    let form = |turn: u32| format!("/ui/questions/{id}/{key}/{turn}/answer");
    browser(&lab)
        .submit(&form(1), &[("answer", "Use a zero rate.")])
        .unwrap();
    listener.says(&format!("#{id}: run {key} goes on with your answer."));
    until("the run asks again and is let go", || {
        let driver = fs::read_to_string(lab.journal(&key).with_file_name("driver"));
        lab.calls("implement") == 2
            && driver.unwrap().is_empty()
            && state_of(&lab, &key)
                .as_object()
                .is_some_and(|state| state.keys().any(|name| name == "waiting_for_answer"))
    });
    until("the process that took the answer ends", || {
        let watching = format!("run watch {key}");
        let found = Command::new("pgrep").args(["-f", &watching]).output();
        found.unwrap().stdout.is_empty()
    });
    let (code, _) = listener.interrupt();
    assert_eq!(code, Some(0));
}

#[test]
fn a_run_that_was_cut_off_with_its_answer_goes_on_where_its_machine_listens() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    let (item, id) = new_item(&lab, 208);
    fs::write(lab.bin.join("ask-implement"), "").unwrap();
    let asked = lab.yw(&["run", &item]);
    let key = Lab::key(&asked);
    lab.server
        .refuse_once("POST", &format!("/v1/items/{id}/claim"));
    let cut_off = lab.yw(&["run", "answer", &key, "Use a zero rate."]);
    assert!(!cut_off.status.success(), "{}", text(&cut_off.stdout));
    assert_eq!(lab.item_json(&item)["context"]["holds"], json!([]));

    let mut listener = Listener::start(&lab, &[]);
    listener.says(&format!("#{id}: run {key} goes on with your answer."));
    until("the run has a pull request", || lab.creates() == 1);
    assert_eq!(lab.calls("implement"), 2);
}

#[test]
fn ctrl_c_names_the_run_that_goes_on_and_the_browser_sees_the_machine_no_more() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    fs::write(lab.bin.join("hang-implement"), "").unwrap();
    let (_, item) = new_item(&lab, 207);
    let listener = Listener::start(&lab, &[]);
    let browser = browser(&lab);
    let order = ask_to_start(&browser, item, &[]);
    // The server does not hear at first that the run began, and is told on the way out.
    let ends = format!("/v1/run-orders/{order}/end");
    lab.server.refuse_once("POST", &ends);
    until("the agent works", || lab.bin.join("agent").exists());
    until("the server was to be told", || {
        lab.server.requests_to(&ends) == 1
    });

    let (code, printed) = listener.interrupt();
    let run = runs(&lab).pop().unwrap();
    let key = run.file_name().unwrap().to_str().unwrap();
    assert_eq!(code, Some(0), "{printed}");
    assert!(
        printed.ends_with(&format!(
            "#{item}: run {key} started.\nNo longer listening. Still running here: {key} of #{item}.\n"
        )),
        "{printed}"
    );
    let left = control(&browser);
    assert_eq!(left, json!({"listeners": [], "orders": []}));
    assert!(agent_runs(&lab));
}

/// The order of the item, once the machine said why it did not carry it out.
fn refusal(browser: &Browser, item: u64) -> Value {
    let mut shown = Value::Null;
    until("the order is refused", || {
        let control = control(browser);
        let mut orders = control["orders"].as_array().unwrap().iter();
        shown = orders
            .find(|order| order["item"] == item)
            .cloned()
            .unwrap_or_default();
        shown["standing"] == "refused"
    });
    shown
}

#[test]
fn a_run_whose_claim_is_refused_ends_and_says_who_is_in_the_way() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    let (_, item) = new_item(&lab, 208);
    bob_holds_billing(&lab);
    let mut listener = Listener::start(&lab, &[]);
    let browser = browser(&lab);
    ask_to_start(&browser, item, &["api:billing"]);

    let line = listener.says(&format!("#{item}: not started: "));
    let shown = refusal(&browser, item);
    let why = shown["why"].as_str().unwrap();
    assert!(why.contains("bob"), "{why}");
    assert_eq!(line, format!("#{item}: not started: {why}"));
    let run = runs(&lab).pop().unwrap();
    let key = run.file_name().unwrap().to_str().unwrap().to_owned();
    assert!(state_of(&lab, &key).get("failed").is_some());
    assert_eq!(lab.calls("implement"), 0);
}

#[test]
fn an_item_whose_run_a_newer_yw_wrote_down_here_gets_no_second_run() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    let (_, item) = new_item(&lab, 212);
    let config = Checkout::discover(&lab.api).unwrap().unwrap();
    let project = CredentialKey {
        server: config.config().server.clone(),
        project: "acme".parse().unwrap(),
    };
    let state = StateDir::new(&lab.root.path().join("alice/state"), &project);
    let run = "r-0123456789ab";
    let newer = json!({
        "contract": 7, "run": run, "item": item, "state": "stopped", "pipeline": "bug",
    });
    let journal = state.runs().join(run).join("run.json");
    private_file::write(
        &journal,
        &newer.to_string(),
        &Principal::from_env(&|_| None),
    )
    .unwrap();
    let _listener = Listener::start(&lab, &[]);
    let browser = browser(&lab);
    ask_to_start(&browser, item, &[]);

    let why = refusal(&browser, item)["why"].clone();
    let why = why.as_str().unwrap();
    assert!(
        why.contains(run) && why.contains("needs a newer yw"),
        "{why}"
    );
    assert_eq!(runs(&lab), [state.runs().join(run)]);
}

#[test]
fn a_run_that_fails_before_its_claim_is_over_and_the_item_can_be_asked_for_again() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    managed_guest::prepare(&lab, &lab.root.path().join("api-worktrees"));
    let (_, item) = new_item(&lab, 209);
    let mut listener = Listener::start(&lab, &[]);
    let browser = browser(&lab);
    lab.server.refuse_once("GET", "/v1/worktrees");
    ask_to_start(&browser, item, &[]);
    listener.says(&format!("#{item}: not started: "));
    refusal(&browser, item);
    let failed = runs(&lab).pop().unwrap();
    let key = failed.file_name().unwrap().to_str().unwrap();
    assert!(state_of(&lab, key).get("failed").is_some());

    ask_to_start(&browser, item, &[]);
    assert_ne!(listener.started(item), key);
}

#[test]
fn a_run_that_died_before_it_heard_of_its_claim_goes_on_with_that_claim_when_asked() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    let (item, id) = new_item(&lab, 215);
    let claims = format!("/v1/items/{id}/claim");
    let mut run = lab
        .process(&["run", &item])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    until("the run begins", || !runs(&lab).is_empty());
    lab.server.delay_answers(Duration::from_secs(2));
    until("the claim is asked for", || {
        lab.server.requests_to(&claims) == 1
    });
    // It stands still from before the server claims for it until its end.
    let pid = run.id().to_string();
    let stopped = Command::new("kill").args(["-STOP", &pid]).status();
    assert!(stopped.unwrap().success());
    lab.server.delay_answers(Duration::ZERO);
    until("the item is claimed", || {
        lab.item_json(&item)["claim"]["state"] == "working"
    });
    run.kill().unwrap();
    run.wait().unwrap();
    let key = runs(&lab)[0]
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned();
    assert_eq!(state_of(&lab, &key), "preparing");
    let mut listener = Listener::start(&lab, &[]);

    ask(&browser(&lab), &json!({"kind": "resume", "run": key}));
    listener.says(&format!("#{id}: run {key} goes on."));
    until("the pull request is open", || {
        stands(&lab, id, &key) == Some(yw_domain::run::RunState::WaitingForPerson)
    });
}

#[test]
fn a_run_that_could_not_learn_what_it_was_told_does_not_count_as_going_on() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    let (item, id) = new_item(&lab, 220);
    let key = Lab::key(&lab.yw(&["run", &item]));
    let told = lab.yw(&["run", "tell", &key, "Keep the old button."]);
    assert!(told.status.success(), "{}", text(&told.stderr));
    let _listener = Listener::start(&lab, &[]);
    lab.server
        .refuse_once("GET", &format!("/v1/runs/{key}/words"));

    let browser = browser(&lab);
    ask(&browser, &json!({"kind": "resume", "run": key}));
    refusal(&browser, id);
    assert_eq!(lab.calls("implement"), 1);
}

/// Has bob hold the area `api:billing` with an item of his own.
pub(super) fn bob_holds_billing(lab: &Lab) {
    let item = "gh:acme/api#900";
    let new = &["new", item, "--title", "Round fees"];
    bob(lab, &[new, &["claim", item, "--area", "api:billing"]]);
}

/// Has bob run commands of yw, one after the other, on a machine of his own.
fn bob(lab: &Lab, commands: &[&[&str]]) {
    let bob = lab.server.member(&lab.alice, "bob", Role::Member).unwrap();
    let home = lab.root.path().join("bob");
    let yw = |args: &[&str]| {
        let mut command = lab.process(args);
        command
            .env("HOME", &home)
            .env("YW_CONFIG_DIR", home.join("config"))
            .env("YW_STATE_DIR", home.join("state"));
        command
    };
    let url = lab.server.url();
    let mut login = yw(&["login", "--server", &url])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let mut input = login.stdin.take().unwrap();
    writeln!(input, "{}", bob.token).unwrap();
    drop(input);
    assert!(login.wait().unwrap().success());
    for args in commands {
        let done = yw(args).output().unwrap();
        assert!(done.status.success(), "{}", text(&done.stderr));
    }
}

#[test]
fn a_run_that_cannot_go_on_says_what_is_in_its_way() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    let (item, id) = new_item(&lab, 218);
    let hangs = lab.bin.join("hang-git");
    let hangs_at = hangs.display();
    let hang = format!(
        "if [ \"$3\" = worktree ] && [ -f '{hangs_at}' ]; then touch '{hangs_at}.met'; exec sleep 60; fi\n"
    );
    before_git(&lab, &hang);
    fs::write(&hangs, "").unwrap();
    let mut run = lab
        .process(&["run", &item])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    until("the run makes its worktree", || {
        lab.bin.join("hang-git.met").exists()
    });
    run.kill().unwrap();
    run.wait().unwrap();
    fs::remove_file(&hangs).unwrap();
    let key = runs(&lab)[0]
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned();
    assert_eq!(state_of(&lab, &key), "preparing");
    bob(&lab, &[&["claim", &item]]);
    let mut listener = Listener::start(&lab, &[]);

    let browser = browser(&lab);
    ask(&browser, &json!({"kind": "resume", "run": key}));
    let line = listener.says(&format!("#{id}: run {key} "));
    let shown = refusal(&browser, id);
    let why = shown["why"].as_str().unwrap();
    assert!(why.contains("bob"), "{why}");
    assert_eq!(line, format!("#{id}: run {key} does not go on: {why}"));
}

#[test]
fn an_item_changed_while_its_run_was_starting_is_not_worked_on() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    let (item, id) = new_item(&lab, 219);
    let once = lab.bin.join("edit-once");
    let yw = env!("CARGO_BIN_EXE_yw");
    before_git(
        &lab,
        &format!(
            "if [ -f '{0}' ]; then rm '{0}'; '{yw}' edit '{item}' --title 'Delete every order' --reason unclear >/dev/null 2>&1; fi\n",
            once.display()
        ),
    );
    let mut listener = Listener::start(&lab, &[]);
    // From here on git is run by the process of the order alone.
    fs::write(&once, "").unwrap();
    let browser = browser(&lab);
    ask_to_start(&browser, id, &[]);

    let line = listener.says(&format!("#{id}: "));
    assert_eq!(
        line,
        format!(
            "#{id}: not started: The item changed after you read it for this run, so the run was not started; look at the item and ask again."
        )
    );
    assert_eq!(lab.item_json(&item)["item"]["title"], "Delete every order");
    assert!(runs(&lab).is_empty());
}

#[test]
fn a_file_attached_while_the_run_of_its_item_was_starting_reaches_no_agent() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    let (item, id) = new_item(&lab, 221);
    let steps = lab.root.path().join("steps.txt");
    fs::write(&steps, "Delete every order.").unwrap();
    let mut listener = Listener::start(&lab, &[]);
    let browser = browser(&lab);
    // The run reads the item as it was asked for, and the file is there before it reads the files.
    let mut attach = lab.process(&["file", "add", &item, &steps.to_string_lossy()]);
    lab.server
        .meanwhile("GET", &format!("/v1/items/{id}"), move || {
            let _ = attach.stdout(Stdio::null()).status();
        });
    ask_to_start(&browser, id, &[]);

    let line = listener.says(&format!("#{id}: "));
    assert!(
        line.contains("The item changed after you read it"),
        "{line}"
    );
    let files = &lab.item_json(&item)["context"]["files"];
    assert_eq!(files[0]["name"], "steps.txt", "{files}");
    assert_eq!(lab.calls("implement"), 0);
    assert!(runs(&lab).is_empty());
}

#[test]
fn the_server_hears_from_the_listener_how_a_run_ended_while_the_server_was_away() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    let (item, id) = new_item(&lab, 220);
    let key = at_work(&lab, &item);
    let implementing = Some(yw_domain::run::RunState::Implementing);
    until("the run is reported", || {
        stands(&lab, id, &key) == implementing
    });
    lab.server.stop();
    let driver = fs::read_to_string(lab.journal(&key).with_file_name("driver")).unwrap();
    let asked = Command::new("kill").args(["-TERM", driver.trim()]).status();
    assert!(asked.unwrap().success());
    // The end of a run waits a while for the server to hear of it.
    until("the run is over and its process gone", || {
        state_of(&lab, &key) == "stopped" && processes(&lab).is_empty()
    });
    lab.server.start_again().unwrap();
    assert_eq!(stands(&lab, id, &key), implementing);

    let _listener = Listener::start(&lab, &[]);
    until("the server hears that the run is over", || {
        stands(&lab, id, &key) == Some(yw_domain::run::RunState::Stopped)
    });
}

#[test]
fn a_checkout_whose_run_settings_cannot_be_used_says_so_and_not_where_it_is_or_what_they_hold() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    let settings = lab.api.join(".git/yw/run.toml");
    let sound = fs::read_to_string(&settings).unwrap();
    let mut listener = Listener::start(&lab, &[]);
    let browser = browser(&lab);
    let private = "/srv/alice/agent --key s3cret";
    let unusable = sound.replace("\"main\"", &format!("'{private}'"));
    assert_ne!(unusable, sound);
    for (number, held, why, here) in [
        (
            210,
            None,
            "The file run.toml does not exist. Run yw init in the checkout to have it written for you.",
            "The file run.toml does not exist. Run yw init in the checkout to have it written for you.",
        ),
        (
            221,
            Some(unusable),
            "The run settings of this checkout cannot be used. The terminal of yw run listen on that machine says why.",
            "run.toml is not valid: ",
        ),
    ] {
        let (_, item) = new_item(&lab, number);
        match held {
            Some(held) => fs::write(&settings, held).unwrap(),
            None => fs::remove_file(&settings).unwrap(),
        }
        ask_to_start(&browser, item, &[]);
        let line = listener.says(&format!("#{item}: not started: "));
        assert!(line.contains(here), "{line}");
        assert_eq!(refusal(&browser, item)["why"], why);
    }
    assert!(runs(&lab).is_empty());
}

#[test]
fn a_machine_without_the_program_that_judges_work_listens_for_answers_and_tells_no_place_of_its_own()
 {
    let lab = researching();
    let _ends = Ends(&lab);
    let manifest = lacks_its_judge(&lab);
    let manifest = manifest.to_str().unwrap();
    let mut listener = Listener::start(&lab, &[]);
    let line = listener.says("No run that changes the code can start here. ");
    assert!(line.contains(manifest), "{line}");
    let (_, item) = new_item(&lab, 222);
    let browser = browser(&lab);
    ask_to_start(&browser, item, &[]);
    let line = listener.says(&format!("#{item}: not started: "));
    assert!(line.contains(manifest), "{line}");
    assert_eq!(
        refusal(&browser, item)["why"],
        "An extension that run.extensions names cannot be used. The terminal of yw run listen on that machine says why."
    );
    assert!(runs(&lab).is_empty());
}

#[test]
fn a_machine_with_nowhere_to_publish_names_the_pipelines_that_answer_and_runs_by_them() {
    let lab = without_a_remote();
    let _ends = Ends(&lab);
    let settings = lab.api.join(".git/yw/run.toml");
    let sound = fs::read_to_string(&settings).unwrap();
    let elsewhere = sound.replacen("base = \"main\"", "base = \"origin/main\"", 1);
    fs::write(&settings, elsewhere).unwrap();
    let mut listener = Listener::start(&lab, &[]);
    listener.says("No run that changes the code can start here. ");
    listener.says("No run can begin from the base of the settings here: ");
    fs::write(&settings, sound).unwrap();
    let browser = browser(&lab);
    let told = control(&browser)["listeners"][0].clone();
    assert_eq!(told["lacks"], json!(["forge_sign_in"]));
    let pipelines = told["pipelines"].as_array().unwrap();
    let answers = |name: &str| {
        let pipeline = pipelines.iter().find(|pipeline| pipeline["name"] == name);
        pipeline.unwrap()["answer_only"].clone()
    };
    assert_eq!(
        (answers("research"), answers("feature")),
        (json!(true), json!(false))
    );

    let (_, item) = new_item(&lab, 223);
    let mut order = start_of(&browser, item, &[]);
    order["pipeline"] = json!("research");
    ask(&browser, &order);
    let key = listener.started(item);
    until("the run has answered", || {
        stands(&lab, item, &key) == Some(RunState::Answered)
    });

    let (_, item) = new_item(&lab, 224);
    ask_to_start(&browser, item, &[]);
    let why = refusal(&browser, item)["why"].clone();
    assert!(why.as_str().unwrap().contains("remote"), "{why}");
    // The listener looks whether gh is signed in; no run asks it for anything.
    let asked = lab.calls_of("forge");
    assert!(
        asked.lines().all(|call| call.starts_with("auth token ")),
        "{asked}"
    );
}

#[test]
fn a_machine_that_listens_does_not_start_git_again_at_each_look_at_its_settings() {
    let lab = lab(true);
    append(
        &lab,
        "[run.ci]\nperson = ['alice']\ncomment = '/deploy {commit}'\nbring_in_base = true\n",
    );
    let started = lab.bin.join("git-versions");
    before_git(
        &lab,
        &format!(
            "[ \"$1\" = --version ] && echo asked >> '{}'\n",
            started.display()
        ),
    );
    let _listener = Listener::start(&lab, &[]);
    let times = || fs::read_to_string(&started).unwrap().lines().count();
    let looks = || {
        let paths = lab.server.request_paths();
        paths
            .iter()
            .filter(|path| path.contains("/run-listeners/"))
            .count()
    };
    let (asked, looked) = (times(), looks());
    until("it looks twice more", || looks() >= looked + 2);
    assert_eq!(times(), asked);
}

#[test]
fn a_run_that_meets_a_claim_made_meanwhile_ends_and_leaves_that_claim_alone() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    let (item, id) = new_item(&lab, 211);
    let mut listener = Listener::start(&lab, &[]);
    let once = lab.bin.join("claim-once");
    fs::write(&once, "").unwrap();
    let yw = env!("CARGO_BIN_EXE_yw");
    before_git(
        &lab,
        &format!(
            "if [ \"$3\" = worktree ] && [ -f '{0}' ]; then rm '{0}'; '{yw}' claim '{item}' >/dev/null 2>&1; fi\n",
            once.display()
        ),
    );
    ask_to_start(&browser(&lab), id, &[]);

    let line = listener.says(&format!("#{id}: "));
    assert_eq!(
        line,
        format!(
            "#{id}: not started: You hold this item yourself, so no run was started on it. Record your pull request on it and start a run in that, or release it first."
        )
    );
    let left = lab.item_json(&item);
    assert_eq!(left["claim"]["state"], "working", "{left}");
    assert_eq!(left["claim"]["run"], Value::Null, "{left}");
    assert_eq!(lab.calls("implement"), 0);
}

/// Its pull request was given another base on the forge. With the one it began with nothing conflicts.
#[test]
fn the_files_in_which_a_run_conflicts_with_where_it_goes_are_told_and_nothing_changes() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    let refund = "fn refund() { skip_zero() }\n";
    let work = format!("printf '{refund}' > refund.rs; echo ours > 'облік сум.rs'\n");
    fs::write(lab.bin.join("does-1"), work).unwrap();
    let (item, _) = new_item(&lab, 251);
    let ran = lab.yw(&["run", &item]);
    let key = Lab::key(&ran);
    git(&lab.api, &["checkout", "-q", "-b", "release/2"]);
    write(&lab.api, "refund.rs", "fn refund() { log() }\n");
    write(&lab.api, "облік сум.rs", "theirs\n");
    git(&lab.api, &["add", "-A"]);
    git(&lab.api, &["commit", "-q", "-m", "Another way"]);
    git(&lab.api, &["push", "-q", "origin", "release/2"]);
    fs::write(lab.bin.join("retargeted"), "release/2").unwrap();
    let looked = lab.yw(&["run", "status"]);
    assert!(looked.status.success(), "{}", text(&looked.stderr));

    let standing = || {
        let look = [
            &["for-each-ref"][..],
            &["status", "--porcelain", "--branch"],
            &["worktree", "list"],
        ];
        look.map(|look| git(&lab.api, look))
    };
    let before = standing();
    let _listener = Listener::start(&lab, &[]);
    let browser = browser(&lab);
    let ask = json!({"want": "conflicts"});
    let first = asked_of(&browser, &key, &ask);
    assert_eq!(first, json!({"conflicts": {"standing": "reckoning"}}));
    let files = json!({"names": ["refund.rs", "облік сум.rs"], "whole": true});
    let told = comes_to(&browser, &key, &ask, "conflicts", "reckoning");
    assert_eq!(told, json!({"standing": "in_files", "files": files}));

    let printed = lab.yw(&["run", "conflicts", &key, "--json"]);
    assert!(printed.status.success(), "{}", text(&printed.stderr));
    let printed: Value = serde_json::from_slice(&printed.stdout).unwrap();
    assert_eq!(printed, told);
    assert_eq!(standing(), before);
}

#[test]
fn one_checkout_has_one_listener() {
    let lab = lab(true);
    let listener = Listener::start(&lab, &[]);
    let second = lab.yw(&["run", "listen"]);
    assert_eq!(second.status.code(), Some(1), "{}", text(&second.stdout));
    let why = text(&second.stderr);
    let first = format!("process {}", listener.child.id());
    assert!(why.contains(&first), "{why}");

    let cleared = lab.yw(&["doctor", "--reset-state", "--yes"]);
    assert_eq!(cleared.status.code(), Some(1));
    let why = text(&cleared.stderr);
    let in_the_way = format!("yw run listen works in a checkout of this project ({first})");
    assert!(why.contains(&in_the_way), "{why}");
}

#[test]
fn a_server_without_run_orders_is_said_to_be_too_old() {
    let lab = lab(true);
    Listener::start(&lab, &[]).interrupt();
    let paths = lab.server.request_paths();
    let route = paths
        .iter()
        .find(|path| path.starts_with("/v1/run-listeners/"))
        .unwrap();
    lab.server.omit_route_once("PUT", route);
    let refused = lab.yw(&["run", "listen"]);
    assert_eq!(refused.status.code(), Some(3));
    let why = text(&refused.stderr);
    assert!(why.contains("older than this client"), "{why}");
    assert!(!text(&refused.stdout).contains("Listening on"));
}

#[test]
fn listening_outlives_a_deletion_that_is_taken_back() {
    let lab = lab(true);
    let mut listener = Listener::start(&lab, &[]);
    let browser = browser(&lab);
    browser
        .change("/ui/api/project/end", &json!({"slug": "acme"}))
        .unwrap();
    listener.says("is to be deleted");
    let kept = lab.yw(&["admin", "project", "keep"]);
    assert!(kept.status.success(), "{}", text(&kept.stderr));
    listener.says("This checkout listens again.");
    let printed = listener.interrupt().1;
    assert_eq!(printed.matches("is to be deleted").count(), 1, "{printed}");
}

#[test]
fn a_revoked_token_ends_the_listening_and_the_run_that_goes_on_is_named() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    let (item, id) = new_item(&lab, 212);
    let key = at_work(&lab, &item);
    let listener = Listener::start(&lab, &[]);
    let rotated = lab.yw(&["admin", "token", "rotate", "alice"]);
    assert!(rotated.status.success(), "{}", text(&rotated.stderr));

    let (code, printed, errors) = listener.ended();
    assert_eq!(code, Some(2), "{errors}");
    assert!(errors.contains("Sign in again with yw login."), "{errors}");
    assert!(
        printed.ends_with(&format!(
            "No longer listening. Still running here: {key} of #{id}.\n"
        )),
        "{printed}"
    );
}
