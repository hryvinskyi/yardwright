//! Publishing a commit for the team, restoring it on another machine, and asking about what is
//! published: the binary, a real clone and the server together.

use std::path::{Path, PathBuf};
use std::process::Output;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use yw_test_server::{Person, two_repositories};

use crate::mcp::Mcp;
use crate::support::{API_REMOTE, Setup, WEB_REMOTE, git, json, status, text, write};

/// A server that keeps graphs, and the checkout of the admin with one commit of code on `main`.
struct Team {
    setup: Setup,
    checkout: PathBuf,
    first: String,
}

impl Team {
    fn new() -> Self {
        let setup = Setup::with_code_graphs();
        let checkout = setup.checkout("api", Some("api"), API_REMOTE);
        write(&checkout, "a.php", "<?php\nfunction send() {}\n");
        write(&checkout, "b.php", "<?php\nfunction pack() { send(); }\n");
        write(&checkout, "c.php", "<?php\nfunction run() { pack(); }\n");
        let first = commit(&checkout);
        Self {
            setup,
            checkout,
            first,
        }
    }

    fn alice(&self) -> &Person {
        &self.setup.alice
    }

    /// `yw` of the admin in their checkout.
    fn yw(&self, args: &[&str]) -> Output {
        let mut command = self.setup.yw(self.alice(), &self.checkout);
        command.args(args).output().unwrap()
    }

    /// What the admin is answered in JSON.
    fn asks(&self, args: &[&str]) -> Value {
        let out = self.yw(&[&["--json"], args].concat());
        assert_eq!(status(&out), 0, "{args:?}");
        json(&out)
    }

    /// Bob's clone of what the admin has committed. His machine has learned nothing.
    fn cloned_as(&self, name: &str) -> PathBuf {
        let clone = self.setup.root.path().join(name);
        let from = self.checkout.to_str().unwrap();
        let to = clone.to_str().unwrap();
        let bytes = "core.autocrlf=false";
        git(
            self.setup.root.path(),
            // Without the last one Git would copy commits that no branch has any more.
            &["clone", "-q", "-c", bytes, from, to, "--no-local"],
        );
        git(&clone, &["remote", "set-url", "origin", API_REMOTE]);
        clone
    }

    /// `yw` of bob, on a machine that keeps what it learns under this name.
    fn bob(&self, machine: &str, clone: &Path, args: &[&str]) -> Output {
        let state = self.setup.root.path().join(machine);
        let mut command = self.setup.yw(&self.setup.bob, clone);
        command.env("YW_STATE_DIR", state).args(args);
        let out = command.output().unwrap();
        assert_eq!(status(&out), 0, "{args:?}");
        out
    }

    /// `yw code publish` of a job that builds the branch `feature` in a clone of its own. Its Git asks
    /// the checkout of the admin where the branch stands.
    fn job(&self, clone: &Path) -> Output {
        let remote = self.checkout.to_str().unwrap();
        let ssh = format!("git upload-pack '{remote}' #");
        let address = "git@github.com:acme/api.git";
        git(clone, &["remote", "set-url", "origin", address]);
        git(clone, &["config", "core.sshCommand", &ssh]);
        git(clone, &["config", "ssh.variant", "ssh"]);
        let mut command = self.setup.yw(self.alice(), clone);
        command
            .env("YW_STATE_DIR", clone.with_extension("state"))
            .env_remove("GIT_SSH_COMMAND")
            .args(["--json", "code", "publish", "--target", "feature"]);
        command.output().unwrap()
    }

    /// Where a target of the repository `api` stands, with its generations and moves.
    fn target(&self, target: &Value) -> Value {
        let catalogue = self.asks(&["code", "catalog"]);
        let repositories = catalogue["repositories"].as_array().unwrap();
        let api = repositories.iter().find(|one| one["repository"] == "api");
        let targets = api.unwrap()["targets"].as_array().unwrap();
        let found = targets.iter().find(|one| one["target"] == *target);
        found.unwrap_or_else(|| panic!("{targets:?}")).clone()
    }

    fn main(&self) -> Value {
        self.target(&json!({"branch": "main"}))
    }
}

/// Commits everything and gives the name of the commit.
fn commit(checkout: &Path) -> String {
    git(checkout, &["add", "-A"]);
    let who = ["-c", "user.name=Tester", "-c", "user.email=t@example.com"];
    let unsigned = ["-c", "commit.gpgsign=false"];
    let what = ["commit", "-q", "--allow-empty", "-m", "more"];
    git(checkout, &[&who[..], &unsigned, &what].concat());
    head(checkout)
}

fn head(checkout: &Path) -> String {
    git(checkout, &["rev-parse", "HEAD"]).trim().to_owned()
}

#[test]
fn a_second_machine_reads_only_what_differs_from_the_published_commit() {
    let team = Team::new();
    let published = team.asks(&["code", "publish"]);
    assert_eq!(published["outcome"], "published", "{published}");
    assert_eq!(published["revision"], team.first.as_str());
    assert_eq!(published["generation"], 1);
    let again = team.asks(&["code", "publish"]);
    assert_eq!(again["was_there"], true, "{again}");
    assert_eq!(
        (&again["generation"], &again["sent"]["packs"]),
        (&json!(1), &json!(0))
    );

    let clone = team.cloned_as("second");
    write(&clone, "c.php", "<?php\nfunction run() { send(); }\n");
    let restored = team.bob("m1", &clone, &["--json", "code", "restore"]);
    let restored = json(&restored);
    assert_eq!(restored["outcome"], "restored", "{restored}");
    assert_eq!(restored["local"]["parsed"], 1, "{restored}");
    assert_eq!(restored["restored"]["differing"], 1, "{restored}");

    let forced = team.bob("m1", &clone, &["--json", "code", "sync", "--force"]);
    assert_eq!(json(&forced)["from_base"], 0, "all of it is read here");

    let ask = ["explore", "send()"];
    let answer = json(&team.bob("m1", &clone, &[&["--json"], &ask[..]].concat()));
    assert_eq!(answer["found"], "yes", "{answer}");
    assert_eq!(answer["base"]["revision"], team.first.as_str());
    assert_eq!(answer["base"]["repository"], "api");
    assert_eq!(answer["restored"]["head"], "same");
    assert_eq!(answer["restored"]["differing"], 1);

    commit(&clone);
    let told = text(&team.bob("m1", &clone, &ask).stdout);
    let over = format!("Over the published {} of main", team.first);
    assert!(told.contains(&over), "{told}");
    assert!(told.contains("HEAD is 1 commit ahead"), "{told}");
    assert!(told.contains("1 file differs"), "{told}");
    let status = json(&team.bob("m1", &clone, &["--json", "code", "status"]));
    let now = &status["published"]["now"];
    assert_eq!(now["revision"], team.first.as_str(), "{status}");
    assert_eq!(now["commits"], json!({"ahead": 1, "behind": 0}));
}

#[test]
fn reading_a_checkout_names_the_published_commit_that_would_have_saved_it() {
    let team = Team::new();
    team.asks(&["code", "publish"]);
    let clone = team.cloned_as("second");
    let sync = || text(&team.bob("m1", &clone, &["code", "sync"]).stdout);
    let first = sync();
    let line = first.lines().find(|line| line.contains("yw code restore"));
    assert!(line.unwrap().contains(&team.first), "{first}");
    // The published commit has neither of the two files that are read now.
    write(&clone, "c.php", "<?php\nfunction run() { send(); }\n");
    write(&clone, "d.php", "<?php\nfunction stop() {}\n");
    let second = sync();
    assert!(second.contains("2 parsed"), "{second}");
    assert!(!second.contains("yw code restore"), "{second}");
}

#[test]
fn a_checkout_that_lies_on_no_published_commit_is_told_which_one_there_is() {
    let team = Team::new();
    let clone = team.cloned_as("second");
    let restore = |clone: &Path| json(&team.bob("m1", clone, &["--json", "code", "restore"]));
    let nothing = restore(&clone);
    assert_eq!(nothing["outcome"], "unavailable", "{nothing}");
    assert_eq!(nothing["available"], Value::Null);
    assert_ne!(nothing["local"]["parsed"], 0, "it is read here instead");

    let second = commit(&team.checkout);
    team.asks(&["code", "publish"]);
    let without = restore(&clone);
    assert_eq!(without["outcome"], "unavailable", "{without}");
    assert_eq!(without["available"]["revision"], second.as_str());
    assert_eq!(without["available"]["is_here"], false);

    let behind = team.cloned_as("third");
    git(&behind, &["checkout", "-q", "--detach", &team.first]);
    let told = text(&team.bob("m1", &behind, &["code", "restore"]).stdout);
    let way = format!("yw code restore --rev {second}");
    assert!(told.contains(&way), "{told}");
    let taken = ["--json", "code", "restore", "--rev", &second];
    let taken = json(&team.bob("m1", &behind, &taken));
    assert_eq!(taken["restored"]["head"], "before", "{taken}");
}

#[test]
fn an_older_commit_and_one_that_went_apart_replace_the_published_one_only_when_it_is_named() {
    let team = Team::new();
    write(&team.checkout, "a.php", "<?php\nfunction send($a) {}\n");
    let second = commit(&team.checkout);
    team.asks(&["code", "publish"]);
    let before = team.main();

    let older = team.yw(&["code", "publish", "--rev", &team.first]);
    assert_eq!(status(&older), 0);
    let told = text(&older.stdout);
    assert!(told.contains("Nothing was published"), "{told}");
    assert!(
        told.contains(&team.first) && told.contains(&second),
        "{told}"
    );

    git(&team.checkout, &["checkout", "-q", "--detach", &team.first]);
    let apart = commit(&team.checkout);
    let publish = ["code", "publish", "--target", "main"];
    let refused = team.yw(&publish);
    assert_eq!(status(&refused), 1);
    let told = text(&refused.stderr);
    assert!(told.contains(&apart) && told.contains(&second), "{told}");

    let unasked = team.yw(&[&publish[..], &["--replace"]].concat());
    assert_eq!(status(&unasked), 2);
    let way = format!("--replace {second}");
    assert!(text(&unasked.stderr).contains(&way));
    let other = team.yw(&[&publish[..], &["--replace", &team.first]].concat());
    assert_eq!(status(&other), 1);
    assert_eq!(team.main(), before);

    let replaced = team.asks(&[&publish[..], &["--replace", &second]].concat());
    assert_eq!(replaced["out_of_order"], true, "{replaced}");
    let main = team.main();
    assert_eq!(main["pointer"]["revision"], apart.as_str());
    let last = &main["moves"][0];
    assert_eq!(last["by"], "alice", "{main}");
    assert_eq!(last["replaced"], second.as_str());
    assert_eq!(last["out_of_order"], true);

    let back = team.asks(&["code", "back", "main", "1"]);
    assert_eq!(back["now"]["revision"], second.as_str(), "{back}");
    assert_eq!(team.main()["pointer"], back["now"]);
}

#[test]
fn a_commit_that_was_overtaken_while_it_was_sent_is_not_published() {
    let team = Team::new();
    let second = commit(&team.checkout);
    let mut faster = team.setup.process_as(&team.alice().handle, &team.checkout);
    faster
        .env("YW_STATE_DIR", team.setup.root.path().join("faster"))
        .args(["code", "publish"]);
    let begins = "/v1/code/api/publications";
    team.setup.server.meanwhile("POST", begins, move || {
        assert!(faster.output().unwrap().status.success());
    });
    let slower = team.asks(&["code", "publish", "--rev", &team.first]);
    assert_eq!(slower["outcome"], "older", "{slower}");
    assert_eq!(slower["published"]["revision"], second.as_str());
    let main = team.main();
    assert_eq!(main["pointer"]["revision"], second.as_str());
    assert_eq!(main["generations"].as_array().unwrap().len(), 1, "{main}");
}

#[test]
fn a_branch_is_published_with_the_commit_it_left_and_again_when_it_was_rebased() {
    let team = Team::new();
    git(&team.checkout, &["checkout", "-q", "-b", "feature"]);
    write(&team.checkout, "a.php", "<?php\nfunction send($a) {}\n");
    let before = commit(&team.checkout);
    let unmeant = |args: &[&str]| {
        let refused = team.yw(&[&["code", "publish"], args].concat());
        assert_eq!(status(&refused), 2, "{args:?}");
        text(&refused.stderr)
    };
    let told = unmeant(&[]);
    assert!(told.contains("--target feature"), "{told}");
    assert!(told.contains("--target main"), "{told}");
    git(&team.checkout, &["checkout", "-q", "--detach"]);
    unmeant(&[]);
    git(&team.checkout, &["checkout", "-q", "main"]);
    unmeant(&["--rev", "feature"]);
    git(&team.checkout, &["checkout", "-q", "feature"]);

    let publish = ["code", "publish", "--target", "feature"];
    let first = team.asks(&publish);
    assert_eq!(first["base"]["target"], json!({"base_of": "feature"}));
    assert_eq!(first["base"]["revision"], team.first.as_str());
    let asked = [
        "--json", "impact", "--repo", "acme/api", "--branch", "feature",
    ];
    let elsewhere = team.setup.elsewhere();
    let mut reader = team.setup.yw(&team.setup.bob, &elsewhere);
    let impact = json(&reader.args(asked).output().unwrap());
    assert_eq!(impact["before"]["state"], "compared", "{impact}");
    let changes = impact["impact"]["result"]["changes"].as_array().unwrap();
    assert!(!changes.is_empty(), "{impact}");

    git(&team.checkout, &["reset", "-q", "--hard", &team.first]);
    write(&team.checkout, "a.php", "<?php\nfunction send($b) {}\n");
    commit(&team.checkout);
    let rebased = team.asks(&publish);
    assert_eq!(rebased["replaced"], before.as_str(), "{rebased}");
    let mut reader = team.setup.yw(&team.setup.bob, &elsewhere);
    let earlier = reader
        .args(asked)
        .args(["--rev", &before])
        .output()
        .unwrap();
    assert_eq!(status(&earlier), 0);
    assert_eq!(json(&earlier)["actual"]["revision"], before.as_str());
    assert_eq!(rebased["out_of_order"], true);
    // The branch does not stand there any more.
    let old = team.yw(&[&publish[..], &["--rev", &before]].concat());
    assert_eq!(status(&old), 1);
}

#[test]
fn a_branch_published_again_at_the_same_commit_takes_the_base_it_has_now() {
    let team = Team::new();
    git(&team.checkout, &["checkout", "-q", "-b", "lower"]);
    write(&team.checkout, "a.php", "<?php\nfunction send($a) {}\n");
    let lower = commit(&team.checkout);
    git(&team.checkout, &["checkout", "-q", "-b", "upper"]);
    let changed = "<?php\nfunction pack($b) { send(); }\n";
    write(&team.checkout, "b.php", changed);
    commit(&team.checkout);
    let publish = ["code", "publish", "--target", "upper"];
    let base = || team.target(&json!({"branch": "upper"}))["generations"][0]["base"].clone();
    team.asks(&publish);
    assert_eq!(base(), team.first.as_str());

    // With the merge of the lower branch, the upper one leaves `main` at another commit.
    git(&team.checkout, &["checkout", "-q", "main"]);
    let who = ["-c", "user.name=Tester", "-c", "user.email=t@example.com"];
    let unsigned = ["-c", "commit.gpgsign=false"];
    let merge = ["merge", "-q", "--no-ff", "-m", "merge", "lower"];
    git(&team.checkout, &[&who[..], &unsigned, &merge].concat());
    git(&team.checkout, &["checkout", "-q", "upper"]);
    let again = team.asks(&publish);
    assert_eq!(again["was_there"], true, "{again}");
    assert_eq!(base(), lower.as_str());
}

#[test]
fn whether_the_server_has_the_base_of_a_branch_is_asked_once_the_commit_was_read() {
    let team = Team::new();
    git(&team.checkout, &["checkout", "-q", "-b", "feature"]);
    write(&team.checkout, "a.php", "<?php\nfunction send($a) {}\n");
    commit(&team.checkout);
    let mut other = team.setup.process_as(&team.alice().handle, &team.checkout);
    other
        .env("YW_STATE_DIR", team.setup.root.path().join("other"))
        .args(["code", "publish", "--target", "main", "--rev", &team.first]);
    // The first catalogue that the command reads does not have the base yet.
    team.setup.server.meanwhile("GET", "/v1/code", move || {
        assert!(other.output().unwrap().status.success());
    });
    let published = team.asks(&["code", "publish", "--target", "feature"]);
    assert_eq!(published["outcome"], "published", "{published}");
    assert_eq!(team.main()["pointer"]["revision"], team.first.as_str());
    assert_eq!(published["base"], Value::Null, "{published}");
}

#[test]
fn a_job_publishes_a_rewritten_branch_only_while_the_remote_says_that_it_stands_there() {
    let team = Team::new();
    git(&team.checkout, &["checkout", "-q", "-b", "feature"]);
    let rewritten = |text: &str| {
        git(&team.checkout, &["reset", "-q", "--hard", &team.first]);
        write(&team.checkout, "a.php", text);
        commit(&team.checkout)
    };
    let published = rewritten("<?php\nfunction send($a) {}\n");
    team.asks(&["code", "publish", "--target", "feature"]);
    rewritten("<?php\nfunction send($b) {}\n");
    let older = team.cloned_as("older");
    let last = rewritten("<?php\nfunction send($c) {}\n");
    let newer = team.cloned_as("newer");

    let refused = team.job(&older);
    assert_eq!(status(&refused), 1);
    assert!(text(&refused.stderr).contains(&published));
    let taken = team.job(&newer);
    assert_eq!(status(&taken), 0);
    let taken = json(&taken);
    assert_eq!(taken["revision"], last.as_str(), "{taken}");
    assert_eq!(taken["replaced"], published.as_str());
    assert_eq!(taken["out_of_order"], true);
}

#[test]
fn a_question_goes_on_into_other_repositories_and_names_them() {
    let team = Team::new();
    let far = "[package]\nname = \"far\"\nversion = \"1.2.0\"\n";
    write(&team.checkout, "Cargo.toml", far);
    write(&team.checkout, "src/lib.rs", "pub fn post() {}\n");
    commit(&team.checkout);
    team.asks(&["code", "publish"]);
    let web = team.setup.checkout("web", Some("web"), WEB_REMOTE);
    let near = "[package]\nname = \"near\"\nversion = \"0.1.0\"\n\n[dependencies]\nfar = \"1\"\n";
    write(&web, "Cargo.toml", near);
    let locked = "[[package]]\nname = \"far\"\nversion = \"1.2.0\"\nsource = \"registry+https://example.com/index\"\n";
    let own = "[[package]]\nname = \"near\"\nversion = \"0.1.0\"\ndependencies = [\"far\"]\n";
    write(
        &web,
        "Cargo.lock",
        &format!("version = 4\n\n{locked}\n{own}"),
    );
    write(&web, "src/lib.rs", "pub fn ask() {\n    far::post();\n}\n");
    let revision = commit(&web);
    let mut publish = team.setup.yw(team.alice(), &web);
    let published = publish.args(["code", "publish"]).output().unwrap();
    assert_eq!(status(&published), 0);

    let elsewhere = team.setup.elsewhere();
    let mut reader = team.setup.yw(&team.setup.bob, &elsewhere);
    let across = format!("web@{revision}");
    reader.args(["explore", "--repo", "api", "--across", &across, "post"]);
    let told = reader.output().unwrap();
    assert_eq!(status(&told), 0);
    let told = text(&told.stdout);
    let read = format!("with web · What was published of {revision}");
    assert!(told.contains(&read), "{told}");
    assert!(
        told.contains("ask (in web)  calls  post  src/lib.rs:2:"),
        "{told}"
    );
}

#[test]
fn published_code_is_asked_about_without_a_checkout() {
    let team = Team::new();
    team.asks(&["code", "publish"]);
    let elsewhere = team.setup.elsewhere();
    let ask = |args: &[&str]| {
        let mut reader = team.setup.yw(&team.setup.bob, &elsewhere);
        reader.args(args).output().unwrap()
    };
    let told = ask(&["explore", "--repo", "acme/api", "send()"]);
    assert_eq!(status(&told), 0);
    let told = text(&told.stdout);
    assert!(told.contains("pack  calls  send"), "{told}");
    assert!(told.contains(&team.first), "{told}");
    let default = ask(&["impact", "--repo", "acme/api", "--branch", "main"]);
    assert_eq!(status(&default), 0);
    let told = text(&default.stdout);
    assert!(told.contains("This is the default branch"), "{told}");
    assert!(!told.contains("yw code publish"), "{told}");
    let unknown = ask(&["explore", "--repo", "acme/none", "send()"]);
    assert_eq!(status(&unknown), 2);
    assert!(text(&unknown.stderr).contains("api"));
}

#[test]
fn an_agent_asks_about_published_code_by_name_and_is_answered_as_by_the_command() {
    let team = Team::new();
    team.asks(&["code", "publish"]);
    git(&team.checkout, &["checkout", "-q", "-b", "feature"]);
    write(&team.checkout, "a.php", "<?php\nfunction send($a) {}\n");
    let branch = commit(&team.checkout);
    team.asks(&["code", "publish", "--target", "feature"]);
    let elsewhere = team.setup.elsewhere();
    let command = |args: &[&str]| {
        let mut reader = team.setup.yw(&team.setup.bob, &elsewhere);
        let sized = [
            "--json", "--depth", "2", "--limit", "16", "--repo", "acme/api",
        ];
        let told = reader.args([args, &sized].concat()).output().unwrap();
        assert_eq!(status(&told), 0);
        json(&told)
    };
    let explored = command(&["explore", "send()"]);
    let question = json!({"query": "send()", "repo": "acme/api"});
    let mut tools = Mcp::start(&team.setup, "bob", &elsewhere);
    assert_eq!(*tools.tool("yw_explore", question.clone()).ok(), explored);
    let compared = json!({"repo": "acme/api", "branch": "feature"});
    let impact = tools.tool("yw_impact", compared);
    assert_eq!(*impact.ok(), command(&["impact", "--branch", "feature"]));
    assert_eq!(impact.ok()["actual"]["revision"], branch.as_str());

    let mut code_only = team.setup.process_as("alice", &team.checkout);
    code_only.arg("code");
    let answer = Mcp::spawn(code_only).tool("yw_explore", question);
    assert_eq!(*answer.ok(), explored);
}

#[test]
fn a_right_that_an_agent_lost_ends_its_answer_and_the_closed_repository_is_as_none() {
    let team = Team::new();
    team.asks(&["code", "publish"]);
    let mut tools = Mcp::start(&team.setup, "bob", &team.setup.elsewhere());
    let mut ask = |fields: Value| tools.tool("yw_explore", fields);
    let mut question = json!({"query": "send()", "repo": "api", "limit": 1});
    let first = ask(question.clone());
    let more = first.ok()["answer"]["more"].as_str().unwrap();
    question["continue"] = json!(more);
    ask(question.clone()).ok();

    let mut settings = two_repositories();
    settings["repos"][1]["code"] = json!({"readers": ["alice"]});
    team.setup.server.settings(team.alice(), settings).unwrap();
    let ended = ask(question);
    let way = "Ask again without `continue`";
    assert!(ended.error().contains(way), "{}", ended.text);
    assert_eq!(ended.structured["error"]["code"], "scope_changed");

    let closed = ask(json!({"query": "send()", "repo": "web"}));
    let nowhere = ask(json!({"query": "send()", "repo": "attic"}));
    assert_eq!(closed.error().replace("web", "attic"), nowhere.error());
}

#[test]
fn a_publication_on_its_way_is_listed_and_can_be_given_up() {
    let team = Team::new();
    let ask = |args: &[&str]| {
        let mut other = team.setup.process_as(&team.alice().handle, &team.checkout);
        other.args(["--json", "code", "publications"]).args(args);
        other
    };
    let (mut list, mut give_up) = (ask(&[]), ask(&["--give-up"]));
    let begins = "/v1/code/api/publications";
    let (told, seen) = mpsc::channel();
    team.setup.server.meanwhile("POST", begins, move || {
        let listed = json(&list.output().unwrap());
        give_up.arg(listed["publications"][0]["id"].as_str().unwrap());
        let left = json(&give_up.output().unwrap());
        told.send((listed, left)).unwrap();
    });
    let ended = team.yw(&["code", "publish"]);
    assert_eq!(status(&ended), 1);
    let (listed, left) = seen.recv().unwrap();
    assert_eq!(listed["publications"][0]["by"], "alice", "{listed}");
    assert_eq!(left["publications"], json!([]), "{left}");
    let catalogue = team.asks(&["code", "catalog"]);
    assert_eq!(catalogue["repositories"][0]["targets"], json!([]));
    assert_eq!(team.asks(&["code", "publish"])["generation"], 1);
}

#[test]
fn publishing_and_restoring_wait_while_the_server_has_no_room() {
    let team = Team::new();
    let server = &team.setup.server;
    server.be_busy_once("POST", "/v1/code/api/publications");
    let published = team.asks(&["code", "publish"]);
    assert_eq!(published["outcome"], "published", "{published}");

    let main = team.main();
    let snapshot = main["generations"][0]["snapshot"].as_str().unwrap();
    server.be_busy_once("GET", &format!("/v1/code/api/snapshots/{snapshot}"));
    let clone = team.cloned_as("second");
    let restored = team.bob("m1", &clone, &["--json", "code", "restore"]);
    assert_eq!(json(&restored)["outcome"], "restored");
}

#[test]
fn what_is_known_here_is_told_whatever_the_server_does() {
    let team = Team::new();
    let known = |case: &str| {
        let began = Instant::now();
        let told = team.asks(&["code", "status"]);
        assert!(began.elapsed() < Duration::from_secs(8), "{case}");
        assert!(told["kept"].is_object(), "{case}: {told}");
        assert_eq!(told["published"], Value::Null, "{case}");
    };
    team.asks(&["code", "sync"]);
    let server = &team.setup.server;
    server.omit_route_once("GET", "/v1/code");
    known("a server without the route");
    server.omit_route_once("GET", "/v1/code");
    let refused = team.yw(&["code", "publish"]);
    assert_eq!(status(&refused), 3);
    assert!(text(&refused.stderr).contains("older than this client"));
    server.delay_answers(Duration::from_secs(20));
    known("a slow server");
    server.delay_answers(Duration::ZERO);
    server.stop();
    known("no server");
}
