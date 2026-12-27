//! A run that a newer `yw` wrote down on this machine: it is there, and this `yw` leaves it alone.

use std::fs;
use std::io::Write as _;
use std::os::unix::process::ExitStatusExt as _;
use std::path::PathBuf;
use std::process::{Command, Output};

use serde_json::json;
use yw_client::credentials::CredentialKey;
use yw_client::private_file::{self, Principal};
use yw_client::server_url::ServerUrl;
use yw_client::state::StateDir;

use crate::support::{API_REMOTE, Setup, json, status, text};

const RUN: &str = "r-0123456789ab";

/// Bob in his checkout, with the journal of a run whose contract no `yw` of today knows.
struct Newer {
    setup: Setup,
    checkout: PathBuf,
    journal: PathBuf,
    written: String,
}

impl Newer {
    fn new() -> Self {
        let setup = Setup::new();
        let checkout = setup.checkout("api", Some("api"), API_REMOTE);
        let key = CredentialKey {
            server: ServerUrl::parse(&setup.server.url()).unwrap(),
            project: "acme".parse().unwrap(),
        };
        let state = StateDir::new(&setup.home(&setup.bob).join("state"), &key);
        let journal = state.runs().join(RUN).join("run.json");
        let written = json!({
            "contract": 2, "run": RUN, "item": 42, "state": "waiting_for_approval",
            "pipeline": "plan-first", "record": {"its": "own"},
        })
        .to_string();
        private_file::write(&journal, &written, &Principal::from_env(&|_| None)).unwrap();
        Self {
            setup,
            checkout,
            journal,
            written,
        }
    }

    fn yw(&self, args: &[&str]) -> Output {
        let mut command = self.setup.yw(&self.setup.bob, &self.checkout);
        command.args(args).output().unwrap()
    }

    /// Checks that the journal is as the newer `yw` left it.
    fn is_untouched(&self, after: &[&str]) {
        let now = fs::read_to_string(&self.journal).unwrap();
        assert_eq!(now, self.written, "{after:?}");
    }
}

#[test]
fn a_run_of_a_newer_yw_is_listed_and_no_command_goes_on_with_it_or_changes_it() {
    let newer = Newer::new();
    let listed = newer.yw(&["run", "status"]);
    assert_eq!(status(&listed), 0);
    let listed = text(&listed.stdout);
    for part in [RUN, "#42", "waiting_for_approval", "needs a newer yw"] {
        assert!(listed.contains(part), "{listed}");
    }
    let told = json(&newer.yw(&["--json", "run", "status"]));
    let fields = json!([{
        "run": RUN, "item": 42, "state": "waiting_for_approval", "pipeline": "plan-first",
        "reason": "newer_yw_needed", "contract": 2, "known_contract": 1,
    }]);
    assert_eq!(told, fields);
    newer.is_untouched(&["status"]);

    for command in ["resume", "stop", "log", "reconcile"] {
        let args = ["--json", "run", command, RUN];
        let refused = newer.yw(&args);
        assert_eq!(status(&refused), 1, "{command}");
        let error = &json(&refused)["error"];
        assert_eq!(error["code"], "newer_yw_needed", "{command}");
        let why = error["message"].as_str().unwrap();
        assert!(
            why.contains("contract 2") && why.contains("contract 1"),
            "{why}"
        );
        newer.is_untouched(&args);
    }
    let mut sync = newer.setup.yw(&newer.setup.bob, &newer.checkout);
    let refused = sync.env("YW_RUN", RUN).args(["--json", "sync"]).output();
    let refused = json(&refused.unwrap());
    assert_eq!(refused["error"]["code"], "newer_yw_needed", "{refused}");
    newer.is_untouched(&["sync"]);

    let left = fs::read_dir(newer.journal.parent().unwrap()).unwrap();
    assert_eq!(left.count(), 1, "nobody took hold of the run");
}

#[test]
fn the_process_at_a_run_of_a_newer_yw_is_asked_to_stop() {
    let newer = Newer::new();
    // The process at a run's work holds the lock on this file and is named in it.
    let mut driver = fs::File::create(newer.journal.with_file_name("driver")).unwrap();
    let mut process = Command::new("sleep").arg("300").spawn().unwrap();
    writeln!(driver, "{}", process.id()).unwrap();
    driver.lock().unwrap();
    let at_work = std::thread::spawn(move || {
        let ended = process.wait().unwrap();
        driver.set_len(0).unwrap();
        drop(driver);
        ended
    });

    let args = ["run", "stop", RUN];
    let stopped = newer.yw(&args);
    assert_eq!(status(&stopped), 0);
    let said = text(&stopped.stdout);
    assert!(
        said.contains(RUN) && said.contains("needs a newer yw"),
        "{said}"
    );
    let sigterm = 15;
    assert_eq!(at_work.join().unwrap().signal(), Some(sigterm));
    newer.is_untouched(&args);
}
