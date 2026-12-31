//! How runs work on a machine that listens, read and changed in the browser.

use std::fs::Permissions;
use std::os::unix::fs::{PermissionsExt as _, symlink};
use std::sync::atomic::{AtomicU32, Ordering};

use super::super::ci::{key_of_the_run, waiting, watched};
use super::super::pipelines::{QUICK, describe};
use super::super::profiles::configured;
use super::*;

#[path = "sealed_setups.rs"]
mod sealed_setups;

/// Where the machine that listens is asked how its runs work.
fn asks(browser: &Browser) -> String {
    let listener = control(browser)["listeners"][0]["listener"].clone();
    format!("/ui/api/run-listeners/{}/asks", listener.as_str().unwrap())
}

/// What the machine answers to `ask`.
pub(super) fn answer(browser: &Browser, ask: &Value) -> Value {
    answer_to(browser, &placed(browser, ask))
}

/// Has the machine asked: where its answer will be.
pub(super) fn placed(browser: &Browser, ask: &Value) -> String {
    let path = asks(browser);
    let asked = browser.change(&path, ask).unwrap();
    format!("{path}/{}", asked["ask"])
}

/// What the machine answers to the ask that was `placed`.
pub(super) fn answer_to(browser: &Browser, placed: &str) -> Value {
    let mut answer = Value::Null;
    until("the machine answers", || {
        answer = browser.read(placed).unwrap()["answer"].clone();
        !answer.is_null()
    });
    answer
}

fn read(browser: &Browser) -> Value {
    answer(browser, &json!({"want": "read"}))
}

/// A wish under the name `key` to have runs work as they do but for what `other` makes of it, by a person
/// who just read how they do.
fn wish(browser: &Browser, key: &str, other: impl FnOnce(&mut Value)) -> Value {
    let read = read(browser);
    let setup = &read["stands"]["setup"];
    let look = &setup["pull_request"];
    let mut wanted = json!({
        "implementer": null, "reviewer": null,
        "profiles": setup["profiles"].as_object().unwrap().keys().map(|name| json!({
            "name": name, "was": name, "implementer": "kept", "reviewer": "kept",
        })).collect::<Vec<_>>(),
        "pipeline": null, "base": null, "branch_prefix": setup["branch_prefix"],
        "pull_request": {
            "describe": look["describe"], "draft": look["draft"], "template": look["template"],
            "own_template": null,
        },
    });
    other(&mut wanted);
    let seen = &read["stands"]["digest"];
    json!({"want": "change", "key": key, "seen": seen, "wanted": wanted})
}

/// The answer to such a wish, which no earlier one is.
fn change(browser: &Browser, other: impl FnOnce(&mut Value)) -> Value {
    static CHANGES: AtomicU32 = AtomicU32::new(0);
    let key = format!("change-{}", CHANGES.fetch_add(1, Ordering::Relaxed));
    answer(browser, &wish(browser, &key, other))
}

fn agent(program: &str, model: &str) -> Value {
    json!({"program": program, "model": model, "effort": null})
}

fn settings(lab: &Lab) -> PathBuf {
    lab.api.join(".git/yw/run.toml")
}

/// The answer to a change that this run is in the way of.
fn in_the_way(run: &str, why: &str) -> Value {
    json!({"refused": {"runs_at_work": {"runs": [run], "why": why}}})
}

/// Has every run from now on open its pull request without a description.
fn undescribed(wanted: &mut Value) {
    wanted["pull_request"]["describe"] = json!(false);
}

/// Writes down that a listener of another checkout has just begun to have the run go on.
fn begun_elsewhere(lab: &Lab, run: &str) {
    let runs = kept(lab, "runs");
    let project = runs[0].parent().unwrap().file_name().unwrap();
    let orders = lab.root.path().join("alice/state/run-orders");
    let order = orders.join(project).join("9000");
    fs::create_dir_all(&order).unwrap();
    let kept = json!({"listener": "b".repeat(32), "kind": "resume", "run": run});
    for (file, text) in [("order.json", kept.to_string()), ("started", String::new())] {
        let path = order.join(file);
        fs::write(&path, text).unwrap();
        fs::set_permissions(&path, Permissions::from_mode(0o600)).unwrap();
    }
}

/// Leaves the record of the run as a yw writes it that knows of no such `mark`.
fn without_mark(lab: &Lab, run: &str, mark: &str) {
    let journal = lab.journal(run);
    let mut record: Value = serde_json::from_slice(&fs::read(&journal).unwrap()).unwrap();
    let had = record.as_object_mut().unwrap().remove(mark);
    assert_eq!(had, Some(json!(true)), "{mark}");
    fs::write(&journal, record.to_string()).unwrap();
}

/// Has every run of the lab open its pull request with a description.
fn described(lab: &Lab) {
    let path = settings(lab);
    let usual = fs::read_to_string(&path).unwrap();
    let described = usual.replacen("[[run.checks]]", "describe = true\n[[run.checks]]", 1);
    fs::write(path, described).unwrap();
}

#[test]
fn a_machine_shows_how_its_runs_work_and_changes_nothing_it_cannot_put_right() {
    let lab = lab(true);
    let _listener = Listener::start(&lab, &[]);
    // No run could start by these, and a machine begins to listen only where one can.
    let path = settings(&lab);
    let whole = "[run]\nbase = 'origin/main'\nbranch_prefix = 'agents/night'\ndescribe = true\n\
                 implementer = 'claude-code'\nreviewer = '/srv/alice/agent'\nvariables = ['NPM_HOME']\n\
                 [run.reviewer_profile]\nmodel = 'example-review'\ntimeout = '20m'\n\
                 [run.pull_request]\ndraft = true\ntemplate = 'own'\n\
                 [run.profiles.careful.implementer_profile]\nmodel = 'example-careful'\n\
                 [[run.checks]]\nname = 'tests'\ncommand = 'deploy --token example'\n";
    fs::write(&path, whole).unwrap();
    fs::write(path.with_file_name("pull_request.md"), "## What changed\n").unwrap();
    describe(&lab, "quick", QUICK);
    let browser = browser(&lab);
    let told = read(&browser)["stands"].clone();
    let agent = |program: Value, model: Option<&str>, is_timed: bool| {
        let mut agent = json!({"program": program, "is_timed": is_timed});
        if let Some(model) = model {
            agent["model"] = json!(model);
        }
        agent
    };
    assert_eq!(
        told["setup"],
        json!({
            "implementer": agent(json!({"named": "claude-code"}), None, false),
            "reviewer": agent(json!("unknown"), Some("example-review"), true),
            "profiles": {"careful": {
                "implementer": agent(json!("any"), Some("example-careful"), false),
                "reviewer": null,
            }},
            "pipeline": "feature",
            "base": {"remote": {"remote": "origin", "branch": "main"}},
            "branch_prefix": "agents/night",
            "pull_request": {
                "describe": true, "draft": true, "template": "own",
                "own_template": {"text": "## What changed"},
            },
        })
    );
    assert_eq!(told["programs"][0]["id"], "claude-code", "{told}");
    let pipelines = told["pipelines"].as_object().unwrap().keys();
    assert_eq!(
        pipelines.collect::<Vec<_>>(),
        ["feature", "plan-first", "quick"]
    );
    for kept in ["alice", "deploy", "NPM_HOME", "20m", ".git"] {
        assert!(!told.to_string().contains(kept), "{kept}: {told}");
    }

    git(&lab.api, &["branch", "robots"]);
    let refused = change(&browser, |wanted| wanted["branch_prefix"] = json!("robots"));
    let field = &refused["refused"]["field"];
    assert_eq!(field["field"], "branch_prefix", "{refused}");
    assert!(field["why"].as_str().unwrap().contains("robots"), "{field}");
    assert_eq!(fs::read_to_string(&path).unwrap(), whole);

    // Git finds a commit by this name in the checkout, and it is that of a remote.
    let of_the_checkout = whole.replace("origin/main", "main");
    fs::write(&path, &of_the_checkout).unwrap();
    let refused = change(&browser, |wanted| {
        wanted["base"] = json!("remotes/origin/main");
    });
    assert_eq!(refused["refused"]["field"]["field"], "base", "{refused}");
    assert_eq!(fs::read_to_string(&path).unwrap(), of_the_checkout);
    fs::write(&path, whole).unwrap();

    let template = path.with_file_name("pull_request.md");
    let notes = lab.root.path().join("notes.md");
    fs::rename(&template, &notes).unwrap();
    symlink(&notes, &template).unwrap();
    let own = &read(&browser)["stands"]["setup"]["pull_request"]["own_template"];
    assert_eq!(own, "in_file");
    let written = |wanted: &mut Value| wanted["pull_request"]["own_template"] = json!("## Why");
    assert_eq!(change(&browser, written), json!({"refused": "linked"}));
    assert_eq!(fs::read_to_string(&notes).unwrap(), "## What changed\n");

    let elsewhere = path.with_file_name("elsewhere.toml");
    fs::rename(&path, &elsewhere).unwrap();
    symlink(&elsewhere, &path).unwrap();
    let draft = |wanted: &mut Value| wanted["pull_request"]["draft"] = json!(false);
    assert_eq!(change(&browser, draft), json!({"refused": "linked"}));
    assert_eq!(fs::read_link(&path).unwrap(), elsewhere);
    assert_eq!(fs::read_to_string(&path).unwrap(), whole);

    fs::remove_file(&path).unwrap();
    fs::write(&path, format!("{whole}secret = 'example'\n")).unwrap();
    assert_eq!(read(&browser), json!({"closed": "unusable"}));
    fs::remove_file(&path).unwrap();
    assert_eq!(read(&browser), json!({"closed": "no_file"}));
    assert!(!path.exists());
}

#[test]
fn a_run_asked_for_after_a_change_works_by_it_and_the_terminal_says_what_was_changed() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    let (_, item) = new_item(&lab, 241);
    // They differ in how long their agent may take, and no page is told that.
    let mut usual = fs::read_to_string(settings(&lab)).unwrap();
    for (name, limit) in [("fast", "10m"), ("slow", "60m")] {
        usual.push_str(&format!(
            "\n[run.profiles.{name}.implementer_profile]\nmodel = 'example-1'\ntimeout = '{limit}'\n"
        ));
    }
    fs::write(settings(&lab), &usual).unwrap();
    let mut listener = Listener::start(&lab, &[]);
    let browser = browser(&lab);
    let wish = wish(&browser, "swap-1", |wanted| {
        wanted["profiles"][0]["name"] = json!("slow");
        wanted["profiles"][1]["name"] = json!("fast");
        wanted["implementer"] = agent("claude-code", "example-new");
        wanted["pull_request"]["draft"] = json!(true);
    });
    let changed = answer(&browser, &wish);
    let implementer = &changed["stands"]["setup"]["implementer"];
    assert_eq!(implementer["model"], "example-new", "{changed}");
    let said = listener.says("changed from the browser");
    assert!(
        said.contains("the implementer, the profiles, what pull requests look like."),
        "{said}"
    );
    assert!(!said.contains("example-new"), "{said}");

    // Its answer can be lost, and what a page is told next says that the change was made.
    let made = fs::read_to_string(settings(&lab)).unwrap();
    assert_eq!(answer(&browser, &wish), changed);
    assert_eq!(changed["stands"]["made"], json!(["swap-1"]), "{changed}");
    let mut other = wish.clone();
    other["key"] = json!("swap-2");
    let refused = &answer(&browser, &other)["refused"]["changed"];
    assert_eq!(refused, &changed["stands"]);
    assert_eq!(fs::read_to_string(settings(&lab)).unwrap(), made);
    // The person can have put their file back by then, and it stays so.
    fs::write(settings(&lab), &usual).unwrap();
    let again = &answer(&browser, &wish)["stands"];
    assert_eq!(again["digest"], wish["seen"], "{again}");
    assert_eq!(again["made"], json!(["swap-1"]), "{again}");
    assert_eq!(fs::read_to_string(settings(&lab)).unwrap(), usual);
    fs::write(settings(&lab), made).unwrap();

    ask_to_start(&browser, item, &[]);
    let key = listener.started(item);
    until("the pull request is open", || {
        stands(&lab, item, &key) == Some(RunState::WaitingForPerson)
    });
    let args = fs::read_to_string(lab.bin.join("implement-args-1")).unwrap();
    assert!(args.contains("--model example-new"), "{args}");
    let opened = fs::read_to_string(lab.bin.join("opened")).unwrap();
    assert_eq!(opened, "main true");
}

#[test]
fn a_change_that_would_stop_a_run_at_work_is_refused_with_its_name() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    described(&lab);
    fs::write(lab.bin.join("ask-implement"), "").unwrap();
    let asked = lab.yw(&["run", &lab.item(242, "Skip refunds of zero")]);
    assert!(asked.status.success(), "{}", text(&asked.stderr));
    let asks = Lab::key(&asked);
    let _listener = Listener::start(&lab, &[]);
    let browser = browser(&lab);
    let model = |model: &'static str| {
        move |wanted: &mut Value| wanted["implementer"] = agent("claude-code", model)
    };
    let described = in_the_way(&asks, "described");
    assert_eq!(change(&browser, undescribed), described);
    let changed = change(&browser, model("example-new"));
    assert_eq!(changed["stands"]["described"], json!([]), "{changed}");

    let answered = lab.yw(&["run", "answer", &asks, "No fee: skip it."]);
    assert!(answered.status.success(), "{}", text(&answered.stderr));
    assert_eq!(read(&browser)["stands"]["described"], json!([asks]));
    let changed = change(&browser, undescribed);
    let look = &changed["stands"]["setup"]["pull_request"];
    assert_eq!(look["describe"], false, "{changed}");

    let works = at_work(&lab, &lab.item(243, "Round the bill"));
    without_mark(&lab, &works, "keeps_its_own");
    let before = fs::read_to_string(settings(&lab)).unwrap();
    let older = in_the_way(&works, "led_by_an_older_yw");
    assert_eq!(change(&browser, model("example-newer")), older);
    // Nobody looks who is at a run that a process may be on its way to.
    begun_elsewhere(&lab, &works);
    assert_eq!(change(&browser, model("example-newer")), older);
    assert_eq!(fs::read_to_string(settings(&lab)).unwrap(), before);
}

#[test]
fn a_profile_whose_variable_an_unfinished_run_holds_stays_and_the_run_is_named() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    let given = "environment = { LOG_LEVEL = \"debug-5417\" }";
    configured(
        &lab,
        &format!("[run.profiles.careful.implementer_profile]\n{given}"),
    );
    fs::write(lab.bin.join("ask-implement"), "").unwrap();
    let item = lab.item(245, "Skip refunds of zero");
    let asked = lab.yw(&["run", &item, "--profile", "careful"]);
    assert!(asked.status.success(), "{}", text(&asked.stderr));
    let run = Lab::key(&asked);
    let _listener = Listener::start(&lab, &[]);
    let browser = browser(&lab);
    let whole = fs::read_to_string(settings(&lab)).unwrap();
    let refused = change(&browser, |wanted| wanted["profiles"] = json!([]));
    let field = &refused["refused"]["field"];
    assert_eq!(field["field"], "profiles", "{refused}");
    let why = field["why"].as_str().unwrap();
    assert!(why.contains(&run) && why.contains("Agent tools"), "{why}");
    assert_eq!(fs::read_to_string(settings(&lab)).unwrap(), whole);

    // The program that the machine has takes variables, so the agent can be told to work in it.
    let changed = change(&browser, |wanted| {
        wanted["profiles"][0]["implementer"] =
            json!({"agent": agent("claude-code", "example-new")});
    });
    let agent = &changed["stands"]["setup"]["profiles"]["careful"]["implementer"];
    assert_eq!(agent["has_variables"], true, "{changed}");
    let told = lab.server.request_log();
    for part in ["LOG_LEVEL", "debug-5417"] {
        assert!(!told.iter().any(|request| request.contains(part)), "{part}");
    }
}

/// What such a run would fix after a refused check could not be published.
#[test]
fn a_run_at_work_on_its_open_pull_request_keeps_the_description_on() {
    let lab = watched("describe = true", "");
    let _ends = Ends(&lab);
    let mut works = waiting(&lab, &lab.item(244, "Skip refunds of zero"));
    let run = key_of_the_run(&lab);
    let _listener = Listener::start(&lab, &[]);
    let browser = browser(&lab);
    assert_eq!(change(&browser, undescribed), in_the_way(&run, "described"));
    works.kill().unwrap();
    works.wait().unwrap();
    let changed = change(&browser, undescribed);
    assert_eq!(changed["stands"]["described"], json!([run]), "{changed}");
}

#[test]
fn a_machine_that_takes_no_commands_says_so_to_what_is_sealed_and_does_nothing_else() {
    let lab = lab(true);
    let before = fs::read_to_string(settings(&lab)).unwrap();
    let listener = Listener::start(&lab, &[]);
    let browser = browser(&lab);
    let says = listener.printed().clone();
    let sealed = json!({"want": "sealed", "sealed": "Zm9v-YmFy_09"});
    assert_eq!(answer(&browser, &sealed), json!({"closed": "commands"}));
    // It has a file of settings, so that the answer is about commands and not about the file.
    assert!(read(&browser)["stands"].is_object());
    assert_eq!(*listener.printed(), says);
    assert_eq!(fs::read_to_string(settings(&lab)).unwrap(), before);
}
