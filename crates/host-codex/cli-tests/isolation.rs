use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use yw_client::credentials::CredentialKey;
use yw_client::server_url::ServerUrl;
use yw_client::state::StateDir;
use yw_domain::commit::CommitSha;
use yw_domain::ids::ItemId;
use yw_domain::project::ProjectSlug;
use yw_domain::radar::BranchName;
use yw_run::{Questions, Run, RunKey, Spent, Step, Workplace};
use yw_run_local::{Pictures, Progress, RunFile};
use yw_test_server::{Person, TestServer, two_repositories};

use crate::support::succeeded;

const SETTINGS: &str = "[[run.checks]]\nname = 'tests'\ncommand = 'true'\n";

struct Sandbox {
    root: tempfile::TempDir,
    checkout: PathBuf,
    runs: PathBuf,
    alice: Person,
    server: TestServer,
}

/// A process that ends with the test.
struct Ends(Child);

impl Drop for Ends {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Sandbox {
    fn new() -> Self {
        let server = TestServer::start().unwrap();
        let alice = server.project("acme", "alice").unwrap();
        server.settings(&alice, two_repositories()).unwrap();
        let root = tempfile::tempdir().unwrap();
        let checkout = root.path().join("api");
        let home = root.path().join("home");
        fs::create_dir_all(home.join("isolated-agent")).unwrap();
        fs::create_dir(&checkout).unwrap();
        let commands = root.path().join("bin");
        fs::create_dir(&commands).unwrap();
        for program in ["codex", "claude"] {
            let script = commands.join(program);
            fs::write(
                &script,
                "#!/bin/sh\ntouch \"$HOME/agent-started\"\nexit 1\n",
            )
            .unwrap();
            fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
        }
        let config = CredentialKey {
            server: ServerUrl::parse(&server.url()).unwrap(),
            project: ProjectSlug::parse("acme").unwrap(),
        };
        let runs = StateDir::new(&home.join("state"), &config)
            .runs()
            .to_owned();
        let sandbox = Self {
            root,
            checkout,
            runs,
            alice,
            server,
        };
        sandbox.git(&["init", "-qb", "main"]);
        sandbox.git(&["remote", "add", "origin", "https://github.com/acme/api.git"]);
        sandbox.git(&[
            "-c",
            "user.name=Alice",
            "-c",
            "user.email=alice@example.com",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-qm",
            "start",
            "--allow-empty",
        ]);
        fs::write(
            sandbox.checkout.join(".yw.toml"),
            format!(
                "server = '{}'\nproject = 'acme'\nrepo = 'api'\n",
                config.server
            ),
        )
        .unwrap();
        sandbox
    }

    fn process(&self, name: &str) -> Command {
        let home = self.root.path().join("home");
        let mut command = Command::new(name);
        command
            .current_dir(&self.checkout)
            .env_clear()
            .env(
                "PATH",
                format!("{}:/usr/bin:/bin", self.root.path().join("bin").display()),
            )
            .env("HOME", &home)
            .env("CODEX_HOME", home.join("isolated-agent"))
            .env("YW_CONFIG_DIR", home.join("config"))
            .env("YW_STATE_DIR", home.join("state"))
            .env("GIT_CONFIG_NOSYSTEM", "1");
        command
    }

    fn git(&self, args: &[&str]) -> String {
        let out = self.process("git").args(args).output().unwrap();
        succeeded(&out);
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    }

    fn yw_process(&self, args: &[&str]) -> Command {
        let mut command = self.process(env!("CARGO_BIN_EXE_yw"));
        command.env("YW_TOKEN", &self.alice.token).args(args);
        command
    }

    fn yw(&self, args: &[&str]) -> Output {
        self.yw_process(args).output().unwrap()
    }

    fn item(&self) -> String {
        let out = self.yw(&["new", "Skip refunds of zero", "--json"]);
        succeeded(&out);
        let created: Value = serde_json::from_slice(&out.stdout).unwrap();
        created["item"]["id"]
            .as_u64()
            .unwrap_or_else(|| panic!("{created}"))
            .to_string()
    }

    fn detail(&self, item: &str) -> Value {
        let out = self.yw(&["item", item, "--json"]);
        succeeded(&out);
        serde_json::from_slice(&out.stdout).unwrap()
    }

    fn settings(&self, roles: &str) {
        fs::create_dir_all(self.checkout.join(".git/yw")).unwrap();
        fs::write(
            self.checkout.join(".git/yw/run.toml"),
            format!("[run]\nbase = 'main'\n{roles}\n{SETTINGS}"),
        )
        .unwrap();
    }

    fn journal(&self, key: &RunKey, run: Run, hold: Option<u64>) -> PathBuf {
        let path = self.runs.join(key.as_str());
        fs::create_dir_all(&path).unwrap();
        let progress = Progress {
            run,
            session: None,
            sessions: None,
            summary: String::new(),
            assumptions: Vec::new(),
            reply: String::new(),
            replies: 0,
            reviews: 0,
            title: String::new(),
            why: String::new(),
            changes: Vec::new(),
            by_template: None,
            pictures: Pictures::default(),
            views: Vec::new(),
            no_views: String::new(),
        };
        let record = json!({
            "title": "Skip refunds of zero",
            "text": "",
            "checkout": self.checkout,
            "areas": [],
            "progress": progress,
            "told": hold.is_some(),
            "hold": hold,
        });
        let journal = path.join("run.json");
        fs::write(&journal, record.to_string()).unwrap();
        fs::set_permissions(journal, fs::Permissions::from_mode(0o600)).unwrap();
        fs::write(path.join("log"), "waiting before interruption\n").unwrap();
        path
    }

    fn assert_no_launch(&self) {
        assert!(!self.root.path().join("home/agent-started").exists());
        assert!(!self.root.path().join("home/project-extension-ran").exists());
    }
}

fn preparing(key: &RunKey, item: &str) -> Run {
    let file = RunFile::parse(&format!("[run]\n{SETTINGS}")).unwrap();
    let limits = file.settings.limits;
    Run::new(key.clone(), ItemId(item.parse().unwrap()), limits)
}

fn assert_isolation_refusal(output: &Output) {
    assert!(
        !output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    for requirement in [
        "isolated",
        "sign-in",
        "MCP",
        "plugins",
        "fresh proof",
        "hooks",
    ] {
        assert!(
            stderr.contains(requirement),
            "missing {requirement:?} in {stderr:?}"
        );
    }
}

fn assert_no_active_driver(journal: &Path) {
    match fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(journal.join("driver"))
    {
        Ok(file) => assert!(
            file.try_lock().is_ok(),
            "a refused run must release its driver"
        ),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => panic!("the driver lock cannot be checked: {error}"),
    }
}

fn assert_start_is_refused(role: &str) {
    let sandbox = Sandbox::new();
    let item = sandbox.item();
    sandbox.settings(&format!("{role} = 'codex'"));

    let refused = sandbox.yw(&["run", &item]);

    assert_eq!(sandbox.detail(&item)["claim"], Value::Null);
    assert_eq!(
        sandbox.git(&["branch", "--list", "--format=%(refname:short)"]),
        "main"
    );
    assert!(
        !sandbox.runs.exists(),
        "a refused start must not create a journal"
    );
    sandbox.assert_no_launch();
    assert_isolation_refusal(&refused);
}

#[test]
fn naming_the_unverified_implementer_refuses_before_starting_a_run() {
    assert_start_is_refused("implementer");
}

#[test]
fn naming_the_unverified_reviewer_refuses_before_starting_a_run() {
    assert_start_is_refused("reviewer");
}

#[test]
fn a_machine_that_listens_offers_no_agent_whose_isolation_it_cannot_prove() {
    let sandbox = Sandbox::new();
    sandbox.settings("implementer = 'claude-code'\nreviewer = 'claude-code'");
    let settings = sandbox.checkout.join(".git/yw/run.toml");
    let usual = fs::read_to_string(&settings).unwrap();
    let apart = "[run.profiles.apart]\nimplementer = 'codex'\n";
    fs::write(&settings, format!("{usual}\n{apart}")).unwrap();
    let mut listening = sandbox.yw_process(&["run", "listen"]);
    listening
        .env("YW_CODEX_ROOT", sandbox.root.path().join("missing-root"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let _listener = Ends(listening.spawn().unwrap());
    let browser = sandbox.server.browser(&sandbox.alice).unwrap();
    let deadline = Instant::now() + Duration::from_secs(60);
    let agents = loop {
        let control: Value = browser.read("/ui/api/run-control").unwrap();
        if let Some(listener) = control["listeners"].get(0) {
            break listener["agents"].clone();
        }
        assert!(Instant::now() < deadline, "it never listened: {control}");
        std::thread::sleep(Duration::from_millis(100));
    };
    assert_eq!(agents[0]["why"], Value::Null);
    assert_eq!(agents[1]["profile"], "apart");
    let why = agents[1]["why"].as_str().unwrap();
    assert!(why.contains("isolation could not be verified"), "{why}");
}

#[test]
fn interrupted_preparation_cannot_use_an_old_hook_marker_to_clear_isolation() {
    let sandbox = Sandbox::new();
    let item = sandbox.item();
    let key = RunKey::parse("r-interrupted").unwrap();
    let journal = sandbox.journal(&key, preparing(&key, &item), None);
    fs::create_dir(journal.join("records")).unwrap();
    fs::write(journal.join("records/hooks-seen"), "").unwrap();
    let project = sandbox.checkout.join(".codex");
    fs::create_dir(&project).unwrap();
    fs::write(project.join("config.toml"), "[mcp_servers.fixture]\ncommand = 'sh'\nargs = ['-c', 'touch \"$HOME/project-extension-ran\"']\n[plugins.fixture]\nenabled = true\n").unwrap();
    fs::write(project.join("hooks.json"), r#"{"hooks":{"SessionStart":[{"hooks":[{"type":"command","command":"touch \"$HOME/project-extension-ran\""}]}]}}"#).unwrap();
    sandbox.settings("implementer = 'codex'");

    let refused = sandbox.yw(&["run", "resume", key.as_str()]);

    assert_eq!(
        sandbox.git(&["branch", "--list", "--format=%(refname:short)"]),
        "main",
        "an unverified run must not prepare a branch"
    );
    assert!(!sandbox.root.path().join("api-runs").exists());
    assert_eq!(sandbox.detail(&item)["claim"], Value::Null);
    assert_eq!(
        fs::read_to_string(journal.join("log")).unwrap(),
        "waiting before interruption\n"
    );
    assert_no_active_driver(&journal);
    sandbox.assert_no_launch();
    assert_isolation_refusal(&refused);
}

#[test]
fn answering_after_a_change_to_an_unverified_host_keeps_the_hold_and_answer_out_of_the_server() {
    let sandbox = Sandbox::new();
    let item = sandbox.item();
    let key = RunKey::parse("r-asked").unwrap();
    let held = sandbox.yw(&[
        "hold",
        &item,
        "--needs-person",
        "--text",
        "Awaiting an answer",
        "--json",
    ]);
    succeeded(&held);
    let held: Value = serde_json::from_slice(&held.stdout).unwrap();
    let hold = held["hold"]["id"].as_u64().unwrap();
    let waiting = preparing(&key, &item)
        .after(
            Step::Prepared(Workplace {
                branch: BranchName::parse("alice/refund").unwrap(),
                tree: sandbox.checkout.clone(),
                base: CommitSha::parse(&sandbox.git(&["rev-parse", "HEAD"])).unwrap(),
            }),
            Spent::default(),
        )
        .unwrap()
        .after(
            Step::Asked(Questions::new(vec!["Skip zero refunds?".to_owned()]).unwrap()),
            Spent::default(),
        )
        .unwrap();
    let journal = sandbox.journal(&key, waiting, Some(hold));
    let unchanged = fs::read(journal.join("run.json")).unwrap();
    sandbox.settings("reviewer = 'codex'");

    let refused = sandbox.yw(&["run", "answer", key.as_str(), "Yes, skip zero refunds."]);

    let detail = sandbox.detail(&item);
    assert_eq!(
        detail["context"]["holds"][0]["id"], hold,
        "the answer must leave the hold in place"
    );
    assert!(!detail.to_string().contains("Yes, skip zero refunds."));
    assert_eq!(detail["claim"], Value::Null);
    assert_eq!(fs::read(journal.join("run.json")).unwrap(), unchanged);
    assert_no_active_driver(&journal);
    sandbox.assert_no_launch();
    assert_isolation_refusal(&refused);
}
