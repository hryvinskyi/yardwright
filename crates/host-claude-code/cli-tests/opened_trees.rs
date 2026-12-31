//! A tree in which the member looks at the work of a run and tries it: opened, prepared and removed in a
//! terminal of the run's machine and from the browser.

use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;

use super::super::checks::append;
use super::super::diagnostics::settings;
use super::*;
use crate::support::canonical;

/// What the machine that listens answers when this is asked of the run `key`.
fn trees(browser: &Browser, key: &str, want: &str) -> Value {
    asked_of(browser, key, &json!({ "want": want }))["trees"].clone()
}

/// Waits until the opened tree of the run stands so.
fn stands_so(browser: &Browser, key: &str, standing: &str) -> Value {
    let mut opened = Value::Null;
    until(&format!("the tree is {standing}"), || {
        opened = trees(browser, key, "trees")["opened"].clone();
        opened["standing"] == standing
    });
    opened
}

/// A run whose pull request waits for its member: its key.
fn waiting(lab: &Lab, number: u32) -> String {
    let ran = lab.yw(&["run", &lab.item(number, "Skip refunds of zero")]);
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    Lab::key(&ran)
}

fn opened(lab: &Lab, key: &str) -> PathBuf {
    let opened = lab.yw(&["run", "tree", key]);
    assert!(opened.status.success(), "{}", text(&opened.stderr));
    PathBuf::from(text(&opened.stdout).trim_end())
}

const PREPARES: &str =
    "[[run.prepare]]\nname = \"install\"\ncommand = \"echo installed >> .git-ignored\"\n";

/// Has git ignore what [`PREPARES`] writes, in every tree of the checkout.
fn ignores(lab: &Lab) {
    let exclude = lab.api.join(".git/info/exclude");
    fs::create_dir_all(exclude.parent().unwrap()).unwrap();
    fs::write(exclude, ".git-ignored\n").unwrap();
}

#[test]
fn the_work_of_a_run_that_waits_is_opened_once_and_removed_when_it_holds_nothing_new() {
    let lab = lab(true);
    ignores(&lab);
    append(&lab, PREPARES);
    let item = lab.item(230, "Skip refunds of zero");
    let key = Lab::key(&lab.yw(&["run", &item]));
    let tree = opened(&lab, &key);
    let work = git(&lab.api, &["rev-parse", &lab.branch(&item)]);
    assert_eq!(git(&tree, &["rev-parse", "HEAD"]), work);
    assert_eq!(opened(&lab, &key), tree);
    let prepared = fs::read_to_string(tree.join(".git-ignored")).unwrap();
    assert_eq!(prepared, "installed\n");

    // The run goes on with its branch as ever.
    write(&lab.api, "notes.md", "Two\n");
    git(&lab.api, &["add", "notes.md"]);
    git(&lab.api, &["commit", "-q", "-m", "notes"]);
    let remote = lab.remote();
    git(&lab.api, &["push", "-q", remote.to_str().unwrap(), "main"]);
    let brought = lab.yw(&["run", "bring-in-base", &key]);
    assert!(brought.status.success(), "{}", text(&brought.stderr));
    assert_eq!(git(&tree, &["rev-parse", "HEAD"]), work);

    let looked = lab.yw(&["run", "tree", &key, "--close", "--once-over"]);
    assert!(looked.status.success(), "{}", text(&looked.stderr));
    assert!(tree.exists(), "its pull request is not merged");

    fs::write(tree.join("tried.rs"), "fn tried() {}\n").unwrap();
    let kept = lab.yw(&["run", "tree", &key, "--close"]);
    assert!(!kept.status.success());
    let why = text(&kept.stderr);
    assert!(why.contains("holds changes that are nowhere else"), "{why}");
    assert!(tree.join("tried.rs").exists());
    fs::remove_file(tree.join("tried.rs")).unwrap();
    let closed = lab.yw(&["run", "tree", &key, "--close"]);
    assert!(closed.status.success(), "{}", text(&closed.stderr));
    assert!(!tree.exists());
}

#[test]
fn an_opened_tree_gets_the_files_that_can_be_copied_and_is_not_ready_while_one_is_missing() {
    let lab = lab(true);
    let key = waiting(&lab, 242);
    write(&lab.api, ".git/info/exclude", ".git-ignored\nconfig/\n");
    write(&lab.api, "config/local.toml", "key = 1\n");
    settings(&lab, "copy = ['config/local.toml', 'config/absent.toml']");
    append(&lab, PREPARES);

    let unready = lab.yw(&["run", "tree", &key]);
    assert!(!unready.status.success());
    let missing = "config/absent.toml: it is not in the checkout";
    let why = text(&unready.stderr);
    assert!(why.contains(missing), "{why}");
    let tree = tree(&lab, &key).with_file_name(format!("{key}-open"));
    let held = |file: &str| fs::read_to_string(tree.join(file)).unwrap();
    assert_eq!(held("config/local.toml"), "key = 1\n");
    assert_eq!(held(".git-ignored"), "installed\n");
    let written = fs::read_to_string(lab.journal(&key).with_file_name("opened.json")).unwrap();
    let written: Value = serde_json::from_str(&written).unwrap();
    assert_eq!(written["stage"], "unready");
    assert!(written["why"].as_str().unwrap().contains(missing));

    write(&lab.api, "config/absent.toml", "");
    assert_eq!(opened(&lab, &key), canonical(&tree));
}

/// Has `command`, called stack, clean up after every tree, in place of what did before.
fn cleans_up(lab: &Lab, command: &str) {
    let path = lab.api.join(".git/yw/run.toml");
    let settings = fs::read_to_string(&path).unwrap();
    let rest = settings.split("[[run.clean_up]]").next().unwrap();
    let row = format!("[[run.clean_up]]\nname = 'stack'\ncommand = '{command}'\n");
    fs::write(path, format!("{rest}\n{row}")).unwrap();
}

#[test]
fn an_opened_tree_is_cleaned_up_after_and_kept_only_for_what_is_new_in_it() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    ignores(&lab);
    append(&lab, PREPARES);
    let key = waiting(&lab, 245);
    let tree = opened(&lab, &key);
    let close = || lab.yw(&["run", "tree", &key, "--close"]);
    let mine = tree.join("tried.rs");
    fs::write(&mine, "fn tried() {}\n").unwrap();
    cleans_up(&lab, "touch report.txt");
    let why = text(&close().stderr);
    assert!(why.contains("holds changes that are nowhere else"), "{why}");
    assert!(!tree.join("report.txt").exists());
    // Nothing cleaned up after it, so it is ready still.
    assert_eq!(opened(&lab, &key), tree);
    fs::remove_file(mine).unwrap();

    let kept = close();
    let why = text(&kept.stderr);
    assert!(!kept.status.success());
    let left = "changes appeared in it while the clean-up commands ran";
    assert!(why.contains(left), "{why}");
    let _listener = Listener::start(&lab, &[]);
    let browser = browser(&lab);
    let told = trees(&browser, &key, "trees")["opened"].clone();
    assert_eq!(told["holds_changes"], true);
    assert!(told["why"].as_str().unwrap().contains(left), "{told}");
    fs::remove_file(tree.join("report.txt")).unwrap();
    assert_eq!(opened(&lab, &key), tree);
    cleans_up(&lab, "kill -KILL $PPID");
    assert_eq!(close().status.code(), None);
    assert_eq!(opened(&lab, &key), tree);
    let prepared = fs::read_to_string(tree.join(".git-ignored")).unwrap();
    assert_eq!(prepared, "installed\ninstalled\ninstalled\n");

    cleans_up(&lab, "exit 3");
    trees(&browser, &key, "close_tree");
    let told = stands_so(&browser, &key, "closed");
    let failed = "the clean-up command 'stack' failed (exit status: 3)";
    assert!(told["why"].as_str().unwrap().contains(failed), "{told}");
    assert!(!tree.exists());

    assert_eq!(opened(&lab, &key), tree);
    write(&lab.api, ".git/yw/run.toml", "[run");
    let closed = close();
    let said = text(&closed.stdout);
    assert!(closed.status.success(), "{}", text(&closed.stderr));
    assert!(said.contains("No clean-up command ran"), "{said}");
    assert!(!tree.exists());
}

#[test]
fn nothing_cleans_up_after_a_tree_that_its_person_locked_until_it_is_unlocked() {
    let lab = lab(true);
    let key = waiting(&lab, 246);
    let tree = opened(&lab, &key);
    let place = tree.to_str().unwrap();
    let cleaned = lab.bin.join("cleaned");
    cleans_up(&lab, &format!("echo >> {}", cleaned.display()));
    let times = || fs::read_to_string(&cleaned).map_or(0, |lines| lines.lines().count());
    let close = || lab.yw(&["run", "tree", &key, "--close"]);

    git(&lab.api, &["worktree", "lock", place]);
    let kept = close();
    assert!(!kept.status.success());
    assert_eq!((tree.is_dir(), times()), (true, 0));
    let why = text(&kept.stderr);
    let unlocks = format!("git worktree unlock {place}");
    assert!(why.contains(&unlocks), "{why}");

    git(&lab.api, &["worktree", "unlock", place]);
    let closed = close();
    assert!(closed.status.success(), "{}", text(&closed.stderr));
    assert_eq!((tree.is_dir(), times()), (false, 1));
}

#[test]
fn a_tree_asked_for_in_the_browser_is_prepared_again_when_that_failed_and_then_removed() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    let key = waiting(&lab, 231);
    let may = lab.bin.join("may-install");
    let command = format!(
        "[[run.prepare]]\nname = \"install\"\ncommand = \"echo installs; test -e {}\"\n",
        may.display()
    );
    append(&lab, &command);
    let mut listener = Listener::start(&lab, &[]);
    let browser = browser(&lab);
    let nothing = json!({"own": null, "opened": {"standing": "closed", "why": null}});
    assert_eq!(trees(&browser, &key, "trees"), nothing);

    let own = tree(&lab, &key);
    let elsewhere = own.with_file_name(format!("{key}-open"));
    write(&elsewhere, "mine.txt", "Mine\n");
    trees(&browser, &key, "open_tree");
    let mut why = Value::Null;
    until("why there is no tree", || {
        why = trees(&browser, &key, "trees")["opened"]["why"].clone();
        why.is_string()
    });
    let why = why.as_str().unwrap();
    assert!(why.contains("cannot prove ownership"), "{why}");
    fs::remove_file(elsewhere.join("mine.txt")).unwrap();
    fs::remove_dir(&elsewhere).unwrap();

    let asked = trees(&browser, &key, "open_tree");
    assert_eq!(asked["opened"]["standing"], "opening");
    let unready = stands_so(&browser, &key, "open");
    assert_eq!(unready["is_ready"], false);
    assert_eq!(unready["path"], asked["opened"]["path"]);
    let why = unready["why"].as_str().unwrap();
    assert!(why.contains("install"), "{why}");
    listener.says("has no tree ready for you");
    let path = PathBuf::from(unready["path"].as_str().unwrap());
    let place = path.to_str().unwrap();
    git(&lab.api, &["worktree", "lock", place]);
    trees(&browser, &key, "close_tree");
    listener.says("keeps your tree");
    let kept = stands_so(&browser, &key, "open");
    let why = kept["why"].as_str().unwrap();
    assert!(why.contains("was not removed"), "{why}");
    assert!(path.is_dir());
    git(&lab.api, &["worktree", "unlock", place]);
    fs::write(path.join("tried.rs"), "fn tried() {}\n").unwrap();
    let kept = lab.yw(&["run", "tree", &key, "--close"]);
    assert!(!kept.status.success(), "{kept:?}");
    let changed = trees(&browser, &key, "trees")["opened"].clone();
    let told = (&changed["holds_changes"], &changed["why"]);
    assert_eq!(told, (&json!(true), &unready["why"]));
    fs::remove_file(path.join("tried.rs")).unwrap();
    let end = json!({"want": "outputs", "part": null});
    let outputs = asked_of(&browser, &key, &end)["outputs"].clone();
    let last = outputs.as_array().unwrap().last().unwrap();
    let last = [&last["program"], &last["stage"], &last["end"]];
    assert_eq!(last, ["install", "opening", "failed"]);

    fs::write(may, "").unwrap();
    assert_eq!(
        trees(&browser, &key, "open_tree")["opened"]["standing"],
        "opening"
    );
    let mut ready = Value::Null;
    until("the tree is ready", || {
        ready = trees(&browser, &key, "trees")["opened"].clone();
        ready["is_ready"] == true
    });
    assert_eq!(
        (&ready["holds_changes"], &ready["why"]),
        (&json!(false), &Value::Null)
    );
    trees(&browser, &key, "close_tree");
    stands_so(&browser, &key, "closed");
    assert!(!path.exists());
}

#[test]
fn a_listener_removes_the_tree_of_a_merged_run_unless_it_holds_changes() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    ignores(&lab);
    let (one, other) = (waiting(&lab, 232), waiting(&lab, 233));
    let (unused, changed) = (opened(&lab, &one), opened(&lab, &other));
    let locked = |tree: &Path, mode| {
        let dir = tree.join(".git-ignored");
        fs::set_permissions(dir, fs::Permissions::from_mode(mode)).unwrap();
    };
    write(&unused.join(".git-ignored"), "kept", "");
    locked(&unused, 0o500);
    fs::write(changed.join("tried.rs"), "fn tried() {}\n").unwrap();
    fs::write(lab.bin.join("state"), "MERGED").unwrap();
    for pull in ["acme/api#7", "acme/api#8"] {
        let merged = lab.server.report_merge(&lab.alice, pull, "main", START);
        merged.unwrap();
    }
    let mut listener = Listener::start(&lab, &[]);
    until("the unused tree is gone", || !unused.exists());
    let left = unused.with_file_name(format!("{one}-open-closed-1"));
    let told = listener.says("could not be deleted");
    assert!(told.contains(left.to_str().unwrap()), "{told}");
    until("the listener looked at the other one", || {
        let mut begun = kept(&lab, "run-orders").into_iter();
        let looked = begun.find(|dir| dir.ends_with(format!("{other}-tree")));
        let said = looked.and_then(|dir| fs::read_to_string(dir.join("output")).ok());
        said.is_some_and(|said| said.contains("holds changes"))
    });
    assert!(changed.join("tried.rs").exists());
    let opened = trees(&browser(&lab), &other, "trees")["opened"].clone();
    let told = (&opened["holds_changes"], &opened["why"]);
    assert_eq!(told, (&json!(true), &Value::Null));
    let refused = lab.yw(&["run", "tree", &one]);
    assert!(text(&refused.stderr).contains("is over"), "{refused:?}");
    let gone = trees(&browser(&lab), &one, "trees")["opened"].clone();
    assert_eq!(gone["standing"], "none");
    assert!(gone["why"].as_str().unwrap().contains("is over"), "{gone}");

    locked(&left, 0o700);
    drop(listener);
    let _listener = Listener::start(&lab, &[]);
    until("the rest of its files is gone", || !left.exists());
}

/// Each tree that is opened gets files that the system does not let anybody delete.
#[test]
fn a_listener_names_files_that_stay_of_a_removed_tree_once() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    ignores(&lab);
    let key = waiting(&lab, 239);
    append(
        &lab,
        "[[run.prepare]]\nname = \"install\"\ncommand = \"mkdir .git-ignored && touch .git-ignored/kept && chmod 500 .git-ignored\"\n",
    );
    let tree = opened(&lab, &key);
    let left = |number| tree.with_file_name(format!("{key}-open-closed-{number}"));
    let names = |told: &str| [1, 2].map(|number| told.contains(left(number).to_str().unwrap()));
    let allow = |number| {
        let dir = left(number).join(".git-ignored");
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700)).unwrap();
    };
    let closed = lab.yw(&["run", "tree", &key, "--close"]);
    let closed = text(&closed.stdout);
    assert_eq!(names(&closed), [true, false], "{closed}");

    let mut listener = Listener::start(&lab, &[]);
    let told = listener.says("could not be deleted");
    assert_eq!(names(&told), [true, false], "{told}");
    assert!(!told.contains("tree removed"), "{told}");
    let browser = browser(&lab);
    opened(&lab, &key);
    trees(&browser, &key, "close_tree");
    let told = listener.says("tree removed");
    assert_eq!(names(&told), [false, true], "{told}");
    assert!(!tree.exists());

    // Somebody clears the place away, so the next one gets it.
    allow(2);
    fs::remove_dir_all(left(2)).unwrap();
    trees(&browser, &key, "open_tree");
    stands_so(&browser, &key, "open");
    listener.says("has a tree open");
    trees(&browser, &key, "close_tree");
    let mut told = Vec::new();
    until("the next removal is told", || {
        let printed = listener.printed();
        let removals = printed.lines().filter(|line| line.contains("tree removed"));
        told = removals.map(names).collect();
        told.len() == 2
    });
    assert_eq!(told, [[false, true], [false, true]]);
    allow(1);
    allow(2);
}

/// Has git stand for what happens beside yw while `tree`, in which nothing was changed, is closed: a
/// file is saved in it once it was looked at, and `then` happens when it has left its place and is
/// looked at again.
fn beside_its_removal(lab: &Lab, tree: &Path, then: &str) {
    let (looks, place) = (lab.bin.join("looks"), tree.display());
    let (stands_in, git) = (lab.bin.join("git"), lab.bin.join("git-of-lab"));
    fs::rename(&stands_in, &git).unwrap();
    let script = format!(
        "#!/bin/sh\n\
         if test -e {looks}; then\n\
         case \"$*\" in *--resolve-git-dir*) echo >> {looks};; esac\n\
         if ! test -e {place}; then rm {looks}; {then}; fi\n\
         if test -e {looks} && test $(wc -l < {looks}) -eq 2; then touch {place}/tried.rs; fi\n\
         fi\n\
         exec {git} \"$@\"\n",
        looks = looks.display(),
        git = git.display()
    );
    fs::write(&stands_in, script).unwrap();
    let runs = fs::Permissions::from_mode(0o755);
    fs::set_permissions(&stands_in, runs).unwrap();
    fs::write(&looks, "").unwrap();
}

/// Why the browser is told that the run has no opened tree, which `stands` so.
fn why_none_is_open(browser: &Browser, key: &str, stands: &str) -> String {
    let told = trees(browser, key, "trees")["opened"].clone();
    assert_eq!(told["standing"], stands, "{told}");
    told["why"].as_str().unwrap().to_owned()
}

/// The browser is told that the tree is open and ready, with the file that was saved in it, and nothing
/// of its removal.
fn is_open_as_it_was(browser: &Browser, key: &str) {
    let told = trees(browser, key, "trees")["opened"].clone();
    let told = ["standing", "is_ready", "holds_changes", "why"].map(|of| told[of].clone());
    assert_eq!(json!(told), json!(["open", true, true, null]));
}

/// The machine goes off while the tree is on its way out.
#[test]
fn a_removal_that_was_cut_off_loses_nothing_that_was_saved_in_the_tree() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    let key = waiting(&lab, 240);
    let tree = opened(&lab, &key);
    let bin = lab.bin.display();
    let goes_off = format!(
        "touch {bin}/begun; until test -e {bin}/may-end || ! test -d {bin}; do sleep 0.05; done; kill -KILL $PPID; exit 1"
    );
    beside_its_removal(&lab, &tree, &goes_off);
    let _listener = Listener::start(&lab, &[]);
    let browser = browser(&lab);
    let mut terminal = lab
        .process(&["run", "tree", &key, "--close"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    until("the tree left its place", || lab.bin.join("begun").exists());
    let closing = trees(&browser, &key, "trees")["opened"].clone();
    assert_eq!(closing["standing"], "closing", "{closing}");
    write(&lab.bin, "may-end", "");
    assert_eq!(terminal.wait().unwrap().code(), None);
    assert!(!tree.exists());
    let why = why_none_is_open(&browser, &key, "closed");
    assert!(why.contains("ended before it was gone"), "{why}");

    // Something is in its place by now.
    write(&tree, "mine.txt", "Mine\n");
    let kept = lab.yw(&["run", "tree", &key, "--close"]);
    let why = text(&kept.stderr);
    let aside = tree.with_file_name(format!("{key}-open-closing"));
    assert!(why.contains(aside.to_str().unwrap()), "{why}");
    assert!(aside.join("tried.rs").exists() && tree.join("mine.txt").exists());
    let in_its_place = format!("what is at {key}-open now");
    let why = why_none_is_open(&browser, &key, "closed");
    assert!(why.contains(&in_its_place), "{why}");

    // Its run is over before anybody moved that away.
    fs::write(lab.bin.join("state"), "MERGED").unwrap();
    let merged = lab
        .server
        .report_merge(&lab.alice, "acme/api#7", "main", START);
    merged.unwrap();
    let settled = lab.yw(&["run", "status"]);
    assert!(settled.status.success(), "{}", text(&settled.stderr));
    let why = why_none_is_open(&browser, &key, "none");
    assert!(why.contains(&in_its_place), "{why}");
    fs::remove_dir_all(&tree).unwrap();

    let kept = lab.yw(&["run", "tree", &key, "--close"]);
    let why = text(&kept.stderr);
    assert!(why.contains("holds changes that are nowhere else"), "{why}");
    is_open_as_it_was(&browser, &key);
    fs::remove_file(tree.join("tried.rs")).unwrap();
    let closed = lab.yw(&["run", "tree", &key, "--close"]);
    assert!(closed.status.success(), "{}", text(&closed.stderr));
    assert!(!tree.exists() && !aside.exists());
}

/// An editor saves a file at the tree's path while the tree is on its way out.
#[test]
fn a_tree_whose_place_was_taken_is_told_as_open_again_once_it_is_back() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    let key = waiting(&lab, 241);
    let tree = opened(&lab, &key);
    let saves = format!(
        "mkdir {place}; touch {place}/mine.txt",
        place = tree.display()
    );
    beside_its_removal(&lab, &tree, &saves);
    let kept = lab.yw(&["run", "tree", &key, "--close"]);
    let why = text(&kept.stderr);
    assert!(why.contains("Move away what is there"), "{why}");
    let _listener = Listener::start(&lab, &[]);
    let browser = browser(&lab);
    why_none_is_open(&browser, &key, "closed");

    fs::remove_dir_all(&tree).unwrap();
    assert_eq!(opened(&lab, &key), tree);
    is_open_as_it_was(&browser, &key);
}

#[test]
fn what_is_asked_in_the_browser_waits_for_the_terminal_that_has_the_tree_in_hand() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    let key = waiting(&lab, 238);
    let bin = lab.bin.display();
    let command = format!(
        "[[run.prepare]]\nname = \"install\"\ncommand = \"touch {bin}/begun; until test -e {bin}/may-end || ! test -d {bin}; do sleep 0.05; done\"\n"
    );
    append(&lab, &command);
    let mut listener = Listener::start(&lab, &[]);
    let browser = browser(&lab);
    let terminal = lab
        .process(&["run", "tree", &key])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    until("the terminal prepares it", || {
        lab.bin.join("begun").exists()
    });
    trees(&browser, &key, "close_tree");
    // Longer than somebody in a terminal waits for it.
    thread::sleep(Duration::from_millis(1500));
    let asked = trees(&browser, &key, "trees")["opened"].clone();
    assert_eq!(asked["standing"], "closing", "{}", listener.printed());
    write(&lab.bin, "may-end", "");
    let prepared = terminal.wait_with_output().unwrap();
    assert!(prepared.status.success(), "{}", text(&prepared.stderr));
    listener.says("has your tree removed");
    let path = PathBuf::from(text(&prepared.stdout).trim_end());
    assert!(!path.exists());
}

#[test]
fn a_preparation_that_was_cut_off_is_over_while_the_next_one_goes_on_and_a_removal_waits_for_it() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    let key = waiting(&lab, 235);
    let bin = lab.bin.display();
    let command = format!(
        "[[run.prepare]]\nname = \"install\"\ncommand = \"\"\"\n\
         if ! test -e {bin}/begun; then touch {bin}/begun; kill -KILL $PPID; exit; fi\n\
         until test -e {bin}/may-end || ! test -d {bin}; do sleep 0.05; done\"\"\"\n"
    );
    append(&lab, &command);
    let _listener = Listener::start(&lab, &[]);
    let browser = browser(&lab);
    let ends = || {
        let end = json!({"want": "outputs", "part": null});
        let outputs = asked_of(&browser, &key, &end)["outputs"].clone();
        let outputs = outputs.as_array().unwrap().clone().into_iter();
        let opening = outputs.filter(|output| output["stage"] == "opening");
        opening
            .map(|output| output["end"].clone())
            .collect::<Vec<_>>()
    };
    trees(&browser, &key, "open_tree");
    let cut_off = stands_so(&browser, &key, "open");
    let why = cut_off["why"].as_str().unwrap();
    assert!(why.contains("ended before it was done"), "{why}");
    trees(&browser, &key, "open_tree");
    until("it is prepared again", || ends().len() == 2);
    // Whoever takes the run on meanwhile has nothing to do with it.
    let resumed = lab.yw(&["run", "resume", &key]);
    assert!(resumed.status.success(), "{}", text(&resumed.stderr));
    assert_eq!(ends(), [json!("unknown"), Value::Null]);

    let asked = trees(&browser, &key, "close_tree");
    assert_eq!(asked["opened"]["standing"], "closing");
    let path = PathBuf::from(asked["opened"]["path"].as_str().unwrap());
    assert!(path.is_dir());
    write(&lab.bin, "may-end", "");
    stands_so(&browser, &key, "closed");
    assert!(!path.exists());
}

#[test]
fn what_keeps_a_tree_from_being_ready_is_told_in_full_on_its_machine_alone() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    let key = waiting(&lab, 236);
    append(
        &lab,
        "[[run.prepare]]\nname = \"install\"\ncommand = \"kill -TERM $PPID; sleep 30\"\n",
    );
    let stopped = lab.yw(&["run", "tree", &key]);
    assert!(!stopped.status.success());
    assert!(text(&stopped.stderr).contains("was stopped"), "{stopped:?}");
    // The run itself was asked nothing.
    let log = text(&lab.yw(&["run", "log", &key]).stdout);
    assert!(!log.contains("stop_signal"), "{log}");

    let _listener = Listener::start(&lab, &[]);
    append(&lab, "secret-of-billing = \n");
    let unusable = text(&lab.yw(&["run", "tree", &key]).stderr);
    assert!(unusable.contains("run.toml is not valid"), "{unusable}");
    let told = trees(&browser(&lab), &key, "trees")["opened"].clone();
    let why = told["why"].as_str().unwrap();
    assert!(
        !why.is_empty() && !why.contains("run.toml") && !why.contains("billing"),
        "{why}"
    );
}

#[test]
fn a_tree_whose_making_was_cut_off_is_cleared_away() {
    let lab = lab(true);
    let key = waiting(&lab, 237);
    let tree = opened(&lab, &key);
    let kept = lab.journal(&key).with_file_name("opened.json");
    let written = fs::read_to_string(&kept).unwrap();
    let making = written.replace("\"ready\"", "\"making\"");
    assert_ne!(making, written);
    // Git had written only a part of its files.
    let files = git(&tree, &["ls-files"]);
    let file = tree.join(files.lines().next().unwrap());
    fs::remove_file(&file).unwrap();
    fs::write(&kept, &making).unwrap();
    let closed = lab.yw(&["run", "tree", &key, "--close"]);
    assert!(closed.status.success(), "{}", text(&closed.stderr));
    assert!(!tree.exists());
    assert!(!git(&lab.api, &["worktree", "list"]).contains("-open"));
    assert_eq!(opened(&lab, &key), tree);
    assert!(file.exists());
}

#[test]
fn a_run_at_work_has_its_own_tree_and_needs_no_other() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    let (item, _) = new_item(&lab, 234);
    let key = at_work(&lab, &item);
    let _listener = Listener::start(&lab, &[]);
    let own = opened(&lab, &key);
    assert_eq!(own, canonical(&tree(&lab, &key)));
    let told = trees(&browser(&lab), &key, "open_tree");
    assert_eq!(told["own"], own.to_str().unwrap());
    until("the ask came to nothing", || {
        trees(&browser(&lab), &key, "trees")["opened"] == json!({"standing": "none", "why": null})
    });
}

/// All that the run `key` has on its machine beside its record: the trees and the branches of the checkout,
/// and whether what its first program printed is there.
fn left_here(lab: &Lab, key: &str) -> (String, String, bool) {
    let printed = lab.yw(&["run", "log", key, "--output", "1"]);
    (
        git(&lab.api, &["worktree", "list"]),
        git(&lab.api, &["for-each-ref", "refs/heads"]),
        printed.status.success(),
    )
}

/// The same of a run of which nothing is left, in a checkout with no other tree and no other branch.
fn is_all_gone(lab: &Lab, key: &str) {
    let (trees, branches, printed) = left_here(lab, key);
    assert_eq!(trees.lines().count(), 1, "{trees}");
    assert!(branches.trim_end().ends_with("refs/heads/main"));
    assert_eq!(branches.lines().count(), 1, "{branches}");
    assert!(!printed, "what its programs printed is there");
}

/// Asks to delete what the run left, with these `options`: what is said once that is done.
fn deleted(lab: &Lab, key: &str, options: &[&str]) -> String {
    let gone = lab.yw(&[&["run", "delete", key][..], options].concat());
    assert!(gone.status.success(), "{}", text(&gone.stderr));
    text(&gone.stdout)
}

#[test]
fn what_a_run_left_goes_only_once_nothing_keeps_it_and_stays_on_the_forge() {
    let lab = lab(true);
    let item = lab.item(247, "Skip refunds of zero");
    let key = Lab::key(&lab.yw(&["run", &item]));
    let branch = format!("refs/heads/{}", lab.branch(&item));
    let tree = opened(&lab, &key);
    let whole = left_here(&lab, &key);
    assert!(whole.2, "a program printed something");
    let stays = |options: &[&str], because: &str| {
        let before = left_here(&lab, &key);
        let kept = lab.yw(&[&["run", "delete", &key][..], options].concat());
        assert_eq!(kept.status.code(), Some(1), "{kept:?}");
        let why = text(&kept.stderr);
        assert!(why.contains(because), "{why}");
        assert_eq!(left_here(&lab, &key), before, "{because}");
        why
    };
    stays(&[], "is not over");

    let state = lab.bin.join("state");
    fs::write(&state, "CLOSED").unwrap();
    let settled = lab.yw(&["run", "status"]);
    assert!(settled.status.success(), "{}", text(&settled.stderr));
    // Somebody opens it again and gives it another base.
    fs::remove_file(&state).unwrap();
    fs::write(lab.bin.join("retargeted"), "release/2").unwrap();
    stays(&[], "acme/api#7 is open");
    fs::write(&state, "CLOSED").unwrap();
    let (gh, away) = (lab.bin.join("gh"), lab.bin.join("gh-of-lab"));
    fs::rename(&gh, &away).unwrap();
    fs::write(&gh, "#!/bin/sh\nexit 1\n").unwrap();
    fs::set_permissions(&gh, fs::Permissions::from_mode(0o755)).unwrap();
    stays(&[], "whether acme/api#7 is closed");
    fs::rename(&away, &gh).unwrap();
    let tried = tree.join("tried.rs");
    fs::write(&tried, "fn tried() {}\n").unwrap();
    stays(&[], "holds changes");
    fs::remove_file(tried).unwrap();
    // Nobody can say any more whose that tree is.
    let written = lab.journal(&key).with_file_name("opened.json");
    let lost = written.with_extension("lost");
    fs::rename(&written, &lost).unwrap();
    stays(&[], "is not known here");
    fs::rename(&lost, &written).unwrap();
    git(&lab.api, &["checkout", "-q", &lab.branch(&item)]);
    stays(&[], "is open in");
    git(&lab.api, &["checkout", "-q", "main"]);
    cleans_up(&lab, "touch report.txt");
    stays(&[], "while the clean-up commands ran");
    fs::remove_file(tree.join("report.txt")).unwrap();
    cleans_up(&lab, "true");

    let commits = ["Keep the half cent", "Round the bill"].map(|title| {
        let commit = ["commit-tree", "main^{tree}", "-p", &branch, "-m", title];
        let commit = git(&lab.api, &commit).trim().to_owned();
        git(&lab.api, &["update-ref", &branch, &commit]);
        commit
    });
    for options in [&[][..], &["--with-commits", &commits[0]]] {
        let why = stays(options, "Keep the half cent");
        let goes_with_them = format!("yw run delete {key} --with-commits {}", commits[1]);
        assert!(why.contains("Round the bill"), "{why}");
        assert!(why.contains(&goes_with_them), "{why}");
    }

    let said = deleted(&lab, &key, &["--with-commits", &commits[1]]);
    is_all_gone(&lab, &key);
    git(&lab.remote(), &["rev-parse", "--verify", &branch]);
    assert!(lab.journal(&key).is_file());
    assert_eq!(deleted(&lab, &key, &[]), said);
}

#[test]
fn a_deletion_that_was_cut_off_goes_on_with_what_is_left() {
    let lab = lab(true);
    let key = waiting(&lab, 248);
    let opened = opened(&lab, &key);
    fs::write(lab.bin.join("state"), "MERGED").unwrap();
    super::super::report_merge(&lab);
    let settled = lab.yw(&["run", "status"]);
    assert!(settled.status.success(), "{}", text(&settled.stderr));
    // As one that git did not let go of when the run ended.
    let own = tree(&lab, &key);
    let branch = git(
        &lab.api,
        &[
            "for-each-ref",
            "--format=%(refname:short)",
            "refs/heads/alice",
        ],
    );
    let place = own.to_str().unwrap();
    git(&lab.api, &["worktree", "add", "-q", place, branch.trim()]);
    // The process that deletes ends once that tree left its place for good, before its files are deleted.
    let cut_off = lab.bin.join("cut-off");
    fs::write(&cut_off, "").unwrap();
    let ends = format!(
        "if ! ls -d '{place}' '{place}-closing' 2>/dev/null | grep -q . && rm '{}' 2>/dev/null; then\n\
         kill -KILL $PPID; exit 1; fi\n",
        cut_off.display()
    );
    before_git(&lab, &ends);
    let cut = lab.yw(&["run", "delete", &key]);
    assert_eq!(cut.status.code(), None, "{cut:?}");
    let (_, branches, printed) = left_here(&lab, &key);
    assert!(!own.exists() && printed);
    assert!(opened.is_dir(), "the other tree goes after it");
    assert_eq!(branches.lines().count(), 2, "the branch goes last");

    for _ in 0..2 {
        deleted(&lab, &key, &[]);
        is_all_gone(&lab, &key);
        let files = fs::read_dir(own.parent().unwrap()).unwrap();
        assert_eq!(files.count(), 0, "files of a tree are left");
    }
}

#[test]
fn the_own_tree_of_a_run_that_was_stopped_goes_once_its_work_may_be_lost() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    let cleaned = lab.bin.join("cleaned");
    let clean = format!(
        "echo cleaned; echo >> {}; touch left.txt",
        cleaned.display()
    );
    cleans_up(&lab, &clean);
    let (item, _) = new_item(&lab, 249);
    let key = at_work(&lab, &item);
    let own = tree(&lab, &key);
    let place = own.to_str().unwrap();
    git(&lab.api, &["worktree", "lock", place]);
    lab.yw(&["run", "stop", &key]);
    until("it is stopped", || state_of(&lab, &key) == "stopped");
    assert!(own.is_dir(), "git keeps a tree that somebody locked");
    let before = left_here(&lab, &key);
    let kept = text(&lab.yw(&["run", "delete", &key]).stderr);
    assert!(kept.contains("is locked"), "{kept}");
    git(&lab.api, &["worktree", "unlock", place]);
    let kept = text(&lab.yw(&["run", "delete", &key]).stderr);
    assert!(kept.contains("Work left when the run ended"), "{kept}");
    assert_eq!(left_here(&lab, &key).1, before.1);

    let tip = git(&own, &["rev-parse", "HEAD"]);
    let times = || fs::read_to_string(&cleaned).map_or(0, |lines| lines.lines().count());
    let cleaned_before = times();
    deleted(&lab, &key, &["--with-commits", tip.trim()]);
    is_all_gone(&lab, &key);
    assert!(!own.exists());
    assert_eq!(times(), cleaned_before + 1);
}

/// The first run gave the name of its branch back, and the next one of the item has it.
#[test]
fn deleting_the_work_of_a_run_leaves_the_branch_of_a_later_run_of_the_same_item() {
    for by_hand in [false, true] {
        the_branch_of_a_later_run_stays(by_hand);
    }
}

/// The branch of the first run went with its work, or its person deleted it `by_hand` and yw heard nothing.
fn the_branch_of_a_later_run_stays(by_hand: bool) {
    let lab = lab(true);
    let _ends = Ends(&lab);
    let (item, _) = new_item(&lab, 254);
    let branch = lab.branch(&item);
    let stopped = || {
        let key = at_work(&lab, &item);
        let stopped = lab.yw(&["run", "stop", &key]);
        assert!(stopped.status.success(), "{}", text(&stopped.stderr));
        // The next agent says anew that it works.
        fs::remove_file(lab.bin.join("agent")).unwrap();
        let tip = git(&lab.api, &["rev-parse", &branch]).trim().to_owned();
        (key, tip)
    };
    let (first, tip) = stopped();
    if by_hand {
        git(&lab.api, &["branch", "-D", &branch]);
    } else {
        deleted(&lab, &first, &["--with-commits", &tip]);
        is_all_gone(&lab, &first);
    }

    let (later, tip) = stopped();
    let before = left_here(&lab, &later);
    let elsewhere = text(&lab.yw(&["run", &item, "--from", &first]).stderr);
    assert!(elsewhere.contains("No run was started"), "{elsewhere}");
    deleted(&lab, &first, &[]);
    assert_eq!(left_here(&lab, &later), before);
    assert_eq!(git(&lab.api, &["rev-parse", &branch]).trim(), tip);
    let looked = text(&lab.yw(&["run", "tree", &first]).stderr);
    assert!(
        looked.contains("is not in the checkout any more"),
        "{looked}"
    );
}

/// The first run was cut off before it had a branch, and got the name of the other one's when it went on: once
/// before it had planned a name, and once when it had, and git was to make the branch.
#[test]
fn a_run_that_has_its_branch_since_a_later_one_lost_it_keeps_it_when_the_work_of_that_one_goes() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    let cuts = [
        cut_off(&lab, "cut-off-at-first", &is_written_down(&lab)),
        cut_off(
            &lab,
            "cut-off-at-its-branch",
            "[ \"$3 $4\" = 'worktree add' ]",
        ),
    ];
    for (number, crash) in (255..).zip(cuts) {
        let (item, _) = new_item(&lab, number);
        let branch = lab.branch(&item);
        fs::write(&crash, "").unwrap();
        let first = Lab::key(&lab.yw(&["run", &item]));
        assert!(!crash.exists());

        let later = at_work(&lab, &item);
        let stopped = lab.yw(&["run", "stop", &later]);
        assert!(stopped.status.success(), "{}", text(&stopped.stderr));
        git(&lab.api, &["branch", "-D", &branch]);
        fs::remove_file(lab.bin.join("hang-implement")).unwrap();
        fs::remove_file(lab.bin.join("agent")).unwrap();
        let gone_on = lab.yw(&["run", "resume", &first]);
        assert!(gone_on.status.success(), "{}", text(&gone_on.stderr));
        let tip = git(&lab.api, &["rev-parse", &branch]);
        deleted(&lab, &later, &[]);
        assert_eq!(git(&lab.api, &["rev-parse", &branch]), tip, "{crash:?}");
    }
}

#[test]
fn commits_that_are_nowhere_else_go_only_with_the_word_of_who_was_told_of_them() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    let (item, _) = new_item(&lab, 248);
    let key = at_work(&lab, &item);
    let stopped = lab.yw(&["run", "stop", &key]);
    assert!(stopped.status.success(), "{}", text(&stopped.stderr));
    let branch = lab.branch(&item);
    let files = format!("{branch}^{{tree}}");
    let more = ["commit-tree", &files, "-p", &branch, "-m", "Round halves"];
    let tip = git(&lab.api, &more).trim().to_owned();
    git(&lab.api, &["branch", "--force", &branch, &tip]);

    let mut listener = Listener::start(&lab, &[]);
    let browser = browser(&lab);
    let asked = |ask: &Value| comes_to(&browser, &key, ask, "deletion", "deleting");
    let before = left_here(&lab, &key);
    assert!(before.2, "the agent's program printed something");
    let without = json!({"want": "delete_work"});
    let told = asked(&without);
    assert_eq!(told["standing"], "only_here", "{told}");
    let commits = told["commits"].as_array().unwrap().iter();
    let titles: Vec<_> = commits.map(|commit| commit["title"].clone()).collect();
    assert_eq!(titles, ["Round halves", "Work left when the run ended"]);
    assert_eq!((&told["tip"], &told["more"]), (&json!(tip), &json!(0)));
    assert_eq!(left_here(&lab, &key), before);

    let agreed = json!({"want": "delete_work", "loses": tip});
    let deleted = json!({"standing": "deleted"});
    assert_eq!(asked(&agreed), deleted);
    is_all_gone(&lab, &key);
    assert_eq!(asked(&without), deleted);
    listener.says("has its work deleted");
}
