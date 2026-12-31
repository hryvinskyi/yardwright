//! The pool of worktrees that a machine lends, made and changed by whoever has the code of its terminal.

use std::path::Path;

use yw_domain::worktree::WorktreeName;

use super::*;
use crate::runs::diagnostics::{pool_files, prepared_slot};

/// Makes a worktree as a project's own script does.
const PREPARE: &str =
    r#"git -C "$YW_CHECKOUT" worktree add -q --detach "$YW_WORKTREE_PATH" "$YW_WORKTREE_BASE""#;

/// The ask to have the pool that `stands` be what `other` makes of it, by a person who makes the change
/// `despite` these runs. Where there is none, it is to be one of a single worktree.
fn wish(key: &str, stands: &Value, despite: &[&str], other: impl FnOnce(&mut Value)) -> String {
    let fields = &stands["says"]["fields"];
    let mut wanted = json!({
        "count": 1, "prepare": PREPARE, "reset": "true", "idle": null, "idle_after": null,
        "root": null, "prefix": null, "base": "main",
    });
    if let Some(fields) = fields.as_object() {
        for (field, says) in fields {
            wanted[field] = says.get("is").unwrap_or(says).clone();
        }
    }
    other(&mut wanted);
    let ask = json!({
        "about": "pool", "want": "change", "key": key, "seen": stands["digest"], "wanted": wanted,
        "despite": despite,
    });
    ask.to_string()
}

impl Page<'_> {
    fn pool(&self) -> Value {
        self.asks(r#"{"about":"pool","want":"read"}"#)["pool"].clone()
    }

    /// The answer to somebody who just read of the pool and wants it so.
    fn has_the_pool(&self, key: &str, despite: &[&str], other: impl FnOnce(&mut Value)) -> Value {
        let ask = wish(key, &self.pool()["stands"], despite, other);
        self.asks(&ask)["pool"].clone()
    }

    /// Waits until `ready` worktrees of the pool are and the machine makes no others so.
    fn sees_ready(&self, ready: u8) {
        let wanted = json!({"ready": ready, "preparing": false});
        until("the worktrees are ready", || {
            self.pool()["stands"]["worktrees"] == wanted
        });
    }
}

fn file(lab: &Lab) -> PathBuf {
    settings(lab).with_file_name("worktrees.toml")
}

fn declares(lab: &Lab) -> String {
    fs::read_to_string(file(lab)).unwrap()
}

/// How often the terminal said this.
fn times(listener: &Listener, words: &str) -> usize {
    listener.printed().matches(words).count()
}

#[test]
fn a_pool_made_in_the_browser_is_prepared_once_and_the_next_run_works_in_it() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    let worked_in = lab.root.path().join("worked-in");
    append(
        &lab,
        &format!(
            "[[run.checks]]\nname = 'place'\ncommand = 'pwd -P > {}'\n",
            worked_in.display()
        ),
    );
    let (_, item) = new_item(&lab, 261);
    let (mut listener, code) = taking_commands(&lab);
    let browser = browser(&lab);
    let page = Page::typed(&browser, &code);
    let none = page.pool();
    assert_eq!(none["stands"]["says"], "none", "{none}");
    assert_eq!(none["stands"]["worktrees"], Value::Null, "{none}");

    let two = |wanted: &mut Value| wanted["count"] = json!(2);
    let ask = wish("pool-1", &none["stands"], &[], two);
    let made = &page.asks(&ask)["pool"]["stands"];
    let begun = json!({"ready": 0, "preparing": true});
    assert_eq!(made["worktrees"], begun, "{made}");
    let line = listener.says("made here from the browser");
    assert!(line.contains(": count, prepare, reset, base. "), "{line}");
    page.sees_ready(2);
    listener.says("are ready: 2 of 2.");
    for kept in ["YW_CHECKOUT", "api-worktrees"] {
        assert!(!listener.printed().contains(kept), "{kept}");
    }

    // The answer was lost, so the page asks for the same change again.
    let by_hand = format!("{}# By hand.\n", declares(&lab));
    fs::write(file(&lab), &by_hand).unwrap();
    let again = &page.asks(&ask)["pool"]["stands"];
    assert_eq!(again["made"], json!(["pool-1"]), "{again}");
    let ready = json!({"ready": 2, "preparing": false});
    assert_eq!(again["worktrees"], ready, "{again}");
    assert_eq!(declares(&lab), by_hand);

    ask_to_start(&browser, item, &[]);
    let key = listener.started(item);
    until("the pull request is open", || {
        stands(&lab, item, &key) == Some(RunState::WaitingForPerson)
    });
    let worktree = lab.root.path().join("api-worktrees/worktree1");
    let worktree = fs::canonicalize(worktree).unwrap();
    let place = fs::read_to_string(worked_in).unwrap();
    assert_eq!(place.trim(), worktree.to_str().unwrap());
    assert!(!lab.root.path().join("api-runs").exists());
    assert_eq!(times(&listener, "are ready:"), 1);
}

#[test]
fn a_pool_stays_where_it_is_while_somebody_holds_a_worktree_of_it_and_its_commands_change() {
    let lab = lab(true);
    let slot = prepared_slot(&lab);
    let taken = lab.yw(&["worktree", "take"]);
    assert!(taken.status.success(), "{}", text(&taken.stderr));
    let (mut listener, code) = taking_commands(&lab);
    let browser = browser(&lab);
    let page = Page::typed(&browser, &code);
    let elsewhere = |wanted: &mut Value| {
        wanted["root"] = json!("../elsewhere");
        wanted["prepare"] = json!(PREPARE);
    };

    // The server refuses the first question about holds, and nobody asks it for the sake of a command.
    lab.server.refuse_once("GET", "/v1/worktrees");
    let resets = |wanted: &mut Value| wanted["reset"] = json!("git status");
    let changed = page.has_the_pool("pool-1", &[], resets);
    let reset = &changed["stands"]["says"]["fields"]["reset"];
    assert_eq!(reset["is"], "git status", "{changed}");
    let before = declares(&lab);
    assert!(before.contains("\"git status\""), "{before}");
    let unasked = page.has_the_pool("pool-2", &[], elsewhere);
    assert_eq!(unasked, json!({"refused": "not_written"}));
    listener.says("did not say who holds its worktrees");

    let held = page.has_the_pool("pool-3", &[], elsewhere);
    let worktree = &held["refused"]["held"]["worktrees"][0];
    assert_eq!(worktree["name"], "worktree1", "{held}");
    assert_eq!(worktree["field"], "root", "{held}");
    let holder = worktree["holder"].as_str().unwrap();
    assert!(holder.contains("for work in a worktree"), "{held}");
    let line = listener.says("yw worktree release worktree1");
    assert!(line.contains(&format!(" worktree1: {holder}.")), "{line}");

    // What the server alone knows counts, and so does what this machine alone knows.
    let files = pool_files(&lab, slot.parent().unwrap());
    let name = WorktreeName::parse("worktree1").unwrap();
    let record = files.hold(&name).unwrap();
    files.forget_hold(&name).unwrap();
    assert_eq!(page.has_the_pool("pool-4", &[], elsewhere), held);
    let released = lab.yw(&["worktree", "release", "worktree1"]);
    assert!(released.status.success(), "{}", text(&released.stderr));
    files.remember_hold(&name, &record).unwrap();
    let held = page.has_the_pool("pool-5", &[], elsewhere);
    let worktree = &held["refused"]["held"]["worktrees"][0];
    assert_eq!(worktree["name"], "worktree1", "{held}");
    assert_eq!(declares(&lab), before);

    files.forget_hold(&name).unwrap();
    let moved = page.has_the_pool("pool-6", &[], elsewhere);
    let left_in = moved["stands"]["left_in"].as_str().unwrap();
    assert!(left_in.ends_with("/api-worktrees"), "{moved}");
    let line = listener.says(left_in);
    assert!(line.contains(": prepare, root. "), "{line}");
    page.sees_ready(1);
    assert!(slot.join("refund.rs").exists());
    let new = lab.root.path().join("elsewhere/worktree1/refund.rs");
    assert!(new.exists());
    assert_eq!(page.pool()["stands"].get("left_in"), None);
    assert!(!listener.printed().contains("git status"));
}

#[test]
fn a_pool_is_made_despite_a_run_with_a_tree_of_its_own_once_that_is_named() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    fs::write(lab.bin.join("ask-implement"), "").unwrap();
    let asks = Lab::key(&lab.yw(&["run", &lab.item(262, "Skip refunds of zero")]));
    let (mut listener, code) = taking_commands(&lab);
    let browser = browser(&lab);
    let page = Page::typed(&browser, &code);
    let refused = page.has_the_pool("pool-1", &[], |_| {});
    let runs = json!([{"run": asks, "why": "own_tree"}]);
    assert_eq!(
        refused,
        json!({"refused": {"runs_at_work": {"runs": runs}}})
    );
    assert!(!file(&lab).exists());

    let made = page.has_the_pool("pool-2", &[&asks], |_| {});
    assert_eq!(made["stands"]["made"], json!(["pool-2"]), "{made}");
    assert!(file(&lab).exists());
    let line = listener.says("made here from the browser");
    for words in [&asks, "publishes nothing"] {
        assert!(line.contains(words), "{words}: {line}");
    }
    page.sees_ready(1);
}

#[test]
fn a_worktree_that_cannot_be_prepared_is_told_with_the_reason_and_the_form_puts_it_right() {
    let lab = lab(true);
    let (mut listener, code) = taking_commands(&lab);
    let browser = browser(&lab);
    let page = Page::typed(&browser, &code);
    let fails = |wanted: &mut Value| wanted["prepare"] = json!("exit 5");
    let made = page.has_the_pool("pool-1", &[], fails);
    assert!(made["stands"].is_object(), "{made}");
    let line = listener.says("0 of 1 worktrees");
    assert!(line.contains("worktree1 could not be prepared"), "{line}");
    assert!(line.contains("failed with status 5"), "{line}");
    let (_, log) = line.split_once("its output is in ").unwrap();
    assert!(Path::new(log.trim_end_matches('.')).is_file());
    page.sees_ready(0);

    let right = |wanted: &mut Value| wanted["prepare"] = json!(PREPARE);
    let changed = page.has_the_pool("pool-2", &[], right);
    assert_eq!(changed["stands"]["worktrees"]["preparing"], true);
    page.sees_ready(1);
    listener.says("are ready: 1 of 1.");
}

#[test]
fn a_pool_whose_file_is_a_link_or_no_pool_is_left_alone() {
    let lab = lab(true);
    prepared_slot(&lab);
    let (mut listener, code) = taking_commands(&lab);
    let browser = browser(&lab);
    let page = Page::typed(&browser, &code);
    let before = declares(&lab);
    let elsewhere = settings(&lab).with_file_name("elsewhere.toml");
    fs::rename(file(&lab), &elsewhere).unwrap();
    symlink(&elsewhere, file(&lab)).unwrap();
    let resets = |wanted: &mut Value| wanted["reset"] = json!("git status");
    let refused = page.has_the_pool("pool-1", &[], resets);
    assert_eq!(refused, json!({"refused": "linked"}));
    assert_eq!(fs::read_link(file(&lab)).unwrap(), elsewhere);
    assert_eq!(declares(&lab), before);

    // A page that waits for worktrees asks again and again, and the terminal says the reason once.
    fs::write(&elsewhere, "[worktrees]\ncount = 0\n").unwrap();
    for _ in 0..2 {
        assert_eq!(page.pool(), json!({"closed": "unusable"}));
    }
    listener.says("count is 1 to 32");
    assert_eq!(times(&listener, "count is 1 to 32"), 1);
}

/// A command that ends with its test.
struct Begun(Child);

impl Drop for Begun {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn a_run_that_starts_while_a_pool_is_made_does_not_begin_in_a_tree_of_its_own() {
    let lab = lab(true);
    let item = lab.item(263, "Skip refunds of zero");
    let (_listener, code) = taking_commands(&lab);
    let browser = browser(&lab);
    let page = Page::typed(&browser, &code);
    // It asks git where its pull request goes once it has read the settings, and before it is written
    // down. The answer waits here until there is a pool, or the test is over.
    let [waits, goes_on] = ["waits", "goes-on"].map(|name| lab.bin.join(name));
    let holds_back = format!(
        "if [ \"$3 $4\" = 'remote get-url' ]; then touch '{}'; \
         while [ -d '{}' ] && [ ! -f '{}' ]; do sleep 0.1; done; fi\n",
        waits.display(),
        lab.bin.display(),
        goes_on.display()
    );
    before_git(&lab, &holds_back);
    let run = lab
        .process(&["run", &item])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn();
    let mut run = Begun(run.unwrap());
    until("the run has read the settings", || waits.exists());
    let made = page.has_the_pool("pool-1", &[], |_| {});
    assert!(made["stands"].is_object(), "{made}");
    fs::write(&goes_on, "").unwrap();
    let mut why = String::new();
    let errors = run.0.stderr.take().unwrap();
    BufReader::new(errors).read_to_string(&mut why).unwrap();
    assert!(!run.0.wait().unwrap().success(), "{why}");
    let told = "The run settings changed while the run was starting, so it did not begin.";
    assert!(why.contains(told), "{why}");
    assert_eq!(lab.item_json(&item)["claim"], Value::Null);
    assert_eq!(lab.calls("implement"), 0);
    page.sees_ready(1);
}
