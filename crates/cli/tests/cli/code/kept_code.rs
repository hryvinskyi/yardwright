//! For whom the code of a pool's worktree is kept: a tree that goes from one holder to the next, in a
//! real pool and with the server that keeps its holds.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Output;

use serde_json::{Value, json};

use super::Checkout;
use crate::mcp::Mcp;
use crate::support::{json, status, text, write};
use crate::worktrees::Pool;

/// The file that a committed function lies in.
const LETTERS: (&str, &str) = ("letters.php", "<?php\nfunction send() {}\n");

/// The name of the directory of a hold that is over.
fn over() -> String {
    "0".repeat(64)
}

impl Pool {
    fn explore(&self, tree: &Path, name: &str) -> Output {
        self.yw_in(tree, &["--json", "explore", name])
    }

    /// Whether a function is found by its name.
    fn finds(&self, tree: &Path, name: &str) -> bool {
        let out = self.explore(tree, name);
        assert_eq!(status(&out), 0);
        json(&out)["found"] == "yes"
    }

    /// The directory of everything that is learned of code.
    fn learned(&self) -> PathBuf {
        self.setup.home(&self.setup.alice).join("state/code")
    }

    /// The directory of the one tree that something was learned of.
    fn learned_of_tree(&self) -> PathBuf {
        let mut trees = entries(&self.learned());
        assert_eq!(trees.len(), 1, "{trees:?}");
        trees.remove(0)
    }

    /// Takes the worktree for the hook's session, which is another one than the command line's.
    fn taken_by_another_session(&self, tree: &Path) {
        let command = json!({"tool": {"kind": "shell", "command": "ls"}});
        let allowed = Self::decided(&self.hook(tree, "before-tool", command));
        assert_eq!(allowed["decision"], "no_objection", "{allowed}");
        assert!(self.listed()["worktrees"][0]["held"].is_object());
    }

    fn other_session_ends(&self) {
        Self::decided(&self.hook(&self.checkout, "session-ended", json!({})));
        assert!(self.listed()["worktrees"][0]["held"].is_null());
    }
}

/// What lies in a directory, by path.
fn entries(directory: &Path) -> Vec<PathBuf> {
    let entries = fs::read_dir(directory).unwrap();
    let mut paths: Vec<_> = entries.map(|entry| entry.unwrap().path()).collect();
    paths.sort();
    paths
}

#[test]
fn a_change_of_holder_deletes_what_was_learned_whichever_command_makes_it() {
    let pool = Pool::new(1);
    let tree = pool.take("agent-1");
    write(&tree, LETTERS.0, LETTERS.1);
    assert!(pool.finds(&tree, "send"));
    let learned = pool.learned_of_tree();
    // The place of a tree before its holders were told apart.
    fs::write(learned.join("graph-v3.sqlite3"), "facts").unwrap();
    pool.release("worktree1");
    assert_eq!(entries(&learned), Vec::<PathBuf>::new(), "released");

    let changes: [(&str, &dyn Fn()); 4] = [
        ("taken by a hook", &|| pool.taken_by_another_session(&tree)),
        ("the end of a session", &|| pool.other_session_ends()),
        ("taken", &|| {
            pool.take("agent-2");
        }),
        ("let go by the server", &|| {
            pool.setup.server.advance(time::Duration::minutes(21));
            assert_eq!(pool.upkeep()["let_go"], json!(["worktree1"]));
        }),
    ];
    for (change, make) in changes {
        fs::create_dir(learned.join(over())).unwrap();
        make();
        assert_eq!(entries(&learned), Vec::<PathBuf>::new(), "{change}");
    }
}

#[test]
fn what_was_learned_of_a_worktree_goes_with_its_hold_also_when_its_directory_is_gone() {
    let pool = Pool::new(1);
    let tree = pool.take("agent-1");
    write(&tree, LETTERS.0, LETTERS.1);
    assert!(pool.finds(&tree, "send"));
    let learned = pool.learned_of_tree();
    fs::remove_dir_all(&tree).unwrap();
    pool.release("worktree1");
    assert_eq!(entries(&learned), Vec::<PathBuf>::new());
}

#[test]
fn a_hold_that_goes_on_keeps_what_was_learned() {
    let pool = Pool::new(1);
    let tree = pool.take("agent-1");
    write(&tree, LETTERS.0, LETTERS.1);
    assert!(pool.finds(&tree, "send"));
    let learned = pool.learned_of_tree();
    let kept = entries(&learned);
    assert!(kept.len() == 1 && kept[0].is_dir(), "{kept:?}");
    let mark = kept[0].join("mark");
    fs::write(&mark, "").unwrap();

    assert_eq!(pool.take("agent-1"), tree, "the same holder asks again");
    pool.setup.server.advance(time::Duration::minutes(21));
    pool.beat("worktree1");
    let upkept = pool.upkeep();
    assert_eq!(upkept["beats"]["retaken"], json!(["worktree1"]), "{upkept}");
    assert!(pool.finds(&tree, "send"));
    assert_eq!(entries(&learned), kept);
    assert!(mark.exists());
}

#[test]
fn a_worktree_of_another_session_is_told_to_nobody_else() {
    let pool = Pool::new(1);
    let tree = pool.take("agent-1");
    write(&tree, LETTERS.0, LETTERS.1);
    pool.release("worktree1");
    pool.taken_by_another_session(&tree);
    let refused = pool.explore(&tree, "send");
    assert_eq!(status(&refused), 1);
    let why = text(&refused.stderr);
    assert!(
        why.contains("worktree1 is held by another session"),
        "{why}"
    );
    assert!(!text(&refused.stdout).contains("letters.php"));
    assert!(!pool.learned().exists());
}

#[test]
fn a_session_asks_about_the_tree_it_took_through_its_tools_and_not_about_that_of_another() {
    let pool = Pool::new(1);
    let tree = pool.take("agent-1");
    pool.release("worktree1");
    let mut tools = Mcp::start(&pool.setup, "alice", &tree);
    let mut call = |tool: &str, fields: Value| tools.tool(tool, fields);
    call("yw_worktree_take", json!({"purpose": "write letters"})).ok();
    write(&tree, LETTERS.0, LETTERS.1);
    let question = json!({"query": "send"});
    let answer = call("yw_explore", question.clone());
    assert_eq!(answer.ok()["found"], "yes");
    assert!(
        pool.learned().exists(),
        "what is learned under its own hold is kept"
    );

    call("yw_worktree_release", json!({"name": "worktree1"})).ok();
    pool.taken_by_another_session(&tree);
    let refused = call("yw_explore", question);
    assert!(refused.is_error, "{}", refused.text);
    assert_eq!(refused.structured["error"]["code"], "worktree_held");
    call("yw_worktrees", json!({})).ok();
}

#[test]
fn the_code_of_a_worktree_that_nobody_holds_is_told_and_not_kept() {
    let pool = Pool::new(1);
    let tree = pool.take("agent-1");
    write(&tree, LETTERS.0, LETTERS.1);
    pool.release("worktree1");
    let out = pool.explore(&tree, "send");
    assert_eq!(status(&out), 0);
    assert_eq!(json(&out)["found"], "yes");
    assert!(text(&out.stderr).contains("Nothing is kept"));
    let refused = pool.yw_in(&tree, &["code", "restore"]);
    assert_eq!(status(&refused), 1);
    assert!(text(&refused.stderr).contains("yw worktree take"));
    assert!(!pool.learned().exists());
}

#[test]
fn pruning_a_tree_of_its_own_deletes_what_lies_above_its_directory() {
    let checkout = Checkout::of(&[LETTERS]);
    checkout.told(&["code", "sync"]);
    let tree = entries(&checkout.state().join("code")).remove(0);
    let earlier = tree.join("graph-v3.sqlite3");
    fs::write(&earlier, "facts").unwrap();
    checkout.told(&["code", "sync"]);
    assert!(earlier.exists(), "a question deletes nothing");
    checkout.told(&["code", "prune"]);
    assert_eq!(entries(&tree), [tree.join("own")]);
}

mod with_a_program {
    //! A program outside that has read what one holder did not commit: its word would be told to the next
    //! holder too, because the committed files it is about are the same for both.

    use std::os::unix::fs::PermissionsExt as _;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    use yw_code_model::digest::Digest;

    use super::super::adapters::{SEND, reads_one, script, settings};
    use super::*;
    use crate::support::git;

    /// A pool with a program that calls the function of `one.php` by the word in a file of the worktree,
    /// which is not committed.
    struct Guided {
        pool: Pool,
        word: PathBuf,
        process: PathBuf,
        program: Checkout,
    }

    impl Guided {
        fn new() -> Self {
            let pool = Pool::new(1);
            write(&pool.checkout, "one.php", SEND);
            git(&pool.checkout, &["add", "-A"]);
            git(&pool.checkout, &["commit", "-q", "-m", "letters"]);
            let program = Checkout {
                root: tempfile::tempdir().unwrap(),
                repo: pool.checkout.clone(),
            };
            let around = pool.checkout.parent().unwrap().canonicalize().unwrap();
            let word = around.join("widgets-worktrees/worktree1/word");
            let process = program.root.path().join("process");
            let entry = reads_one(&program);
            fs::write(
                settings(&program),
                format!("{entry}arguments = [{word:?}, {process:?}]\n"),
            )
            .unwrap();
            Self {
                pool,
                word,
                process,
                program,
            }
        }

        fn says(&self, word: &str) {
            fs::write(&self.word, word).unwrap();
        }

        /// From here on the program does not end by itself when nobody talks to it any more.
        fn outlives_its_input(&self) {
            let around = self.program.root.path().canonicalize().unwrap();
            let guide = around.join("guide");
            let body = format!(
                "echo $$ > \"$2\"\n'{}' \"$1\"\nexec sleep 60\n",
                guide.display()
            );
            let stays = script(&self.program, "stays", &body);
            let mut entry = fs::read_to_string(settings(&self.program)).unwrap();
            for (old, new) in [
                (format!("{guide:?}"), format!("{stays:?}")),
                (digest(&guide), digest(&stays)),
            ] {
                assert!(entry.contains(&old), "{entry}");
                entry = entry.replace(&old, &new);
            }
            fs::write(settings(&self.program), entry).unwrap();
        }

        /// Whether the program that was started last still runs.
        fn runs(&self) -> bool {
            let id = fs::read_to_string(&self.process).unwrap();
            let mut asks = Command::new("kill");
            asks.args(["-0", id.trim()]).stderr(Stdio::null());
            asks.status().unwrap().success()
        }
    }

    fn digest(file: &Path) -> String {
        Digest::of(&fs::read(file).unwrap()).to_string()
    }

    #[test]
    fn the_next_holder_finds_nothing_that_was_learned_for_the_one_before() {
        let guided = Guided::new();
        let pool = &guided.pool;
        let tree = pool.take("agent-1");
        guided.says("earlier");
        assert!(pool.finds(&tree, "earlier"));
        let before = entries(&pool.learned_of_tree());

        pool.release("worktree1");
        pool.taken_by_another_session(&tree);
        pool.other_session_ends();
        assert_eq!(pool.take("agent-2"), tree);
        guided.says("later");
        assert!(!pool.finds(&tree, "earlier"));
        assert!(pool.finds(&tree, "later"));
        let now = entries(&pool.learned_of_tree());
        assert_eq!(now.len(), 1);
        assert!(!before.contains(&now[0]));
    }

    #[test]
    fn what_cannot_be_deleted_is_named_and_not_read() {
        let guided = Guided::new();
        let pool = &guided.pool;
        let tree = pool.take("agent-1");
        guided.says("earlier");
        assert!(pool.finds(&tree, "earlier"));
        let kept = entries(&pool.learned_of_tree()).remove(0);
        let may = |mode| {
            let directory = kept.parent().filter(|_| !kept.is_dir()).unwrap_or(&kept);
            fs::set_permissions(directory, fs::Permissions::from_mode(mode)).unwrap();
        };
        may(0o555);
        let released = pool.yw(&["worktree", "release", "worktree1"]);
        may(0o755);
        assert_eq!(status(&released), 0);
        let told = text(&released.stderr);
        assert!(told.contains(kept.to_str().unwrap()), "{told}");
        assert!(kept.exists());

        may(0o555);
        let taken = pool.yw(&["worktree", "take", "--agent", "agent-2"]);
        assert_eq!(status(&taken), 0);
        assert!(text(&taken.stderr).contains(kept.to_str().unwrap()));
        guided.says("later");
        let is_found = pool.finds(&tree, "earlier");
        may(0o755);
        assert!(!is_found);
    }

    #[test]
    fn tools_that_outlive_a_hold_answer_by_the_one_that_stands() {
        let guided = Guided::new();
        let pool = &guided.pool;
        let tree = pool.take("agent-1");
        guided.says("earlier");
        let mut serves = pool.setup.process_as(&pool.setup.alice.handle, &tree);
        serves.arg("code");
        let mut tools = Mcp::spawn(serves);
        let mut ask = |name: &str| tools.tool("yw_explore", json!({"query": name}));
        assert_eq!(ask("earlier").ok()["found"], "yes");
        assert!(guided.runs());
        assert_eq!(pool.take("agent-1"), tree, "the same holder asks again");
        assert_eq!(ask("earlier").ok()["found"], "yes");
        assert!(guided.runs(), "a hold that goes on keeps its programs");

        pool.release("worktree1");
        pool.taken_by_another_session(&tree);
        let refused = ask("earlier");
        assert!(refused.is_error, "{}", refused.structured);
        assert!(
            refused
                .error()
                .contains("worktree1 is held by another session")
        );
        assert!(!guided.runs(), "it has read what the holder before had");

        pool.other_session_ends();
        assert_eq!(pool.take("agent-2"), tree);
        guided.says("later");
        assert_eq!(ask("earlier").ok()["found"], "no");
        assert_eq!(ask("later").ok()["found"], "yes");
    }

    #[test]
    fn a_signal_ends_the_program_of_the_hold_that_stands_however_many_there_were_before() {
        // Each hold has programs of its own. One of many that hears the signal without them must not
        // end the server before the one that knows them.
        const HOLDS: usize = 8;
        let guided = Guided::new();
        guided.outlives_its_input();
        let pool = &guided.pool;
        let tree = pool.take("agent-1");
        pool.release("worktree1");
        let mut tools = Mcp::start(&pool.setup, "alice", &tree);
        for hold in 1..=HOLDS {
            let purpose = json!({"purpose": "write letters"});
            tools.tool("yw_worktree_take", purpose).ok();
            guided.says("letters");
            let answer = tools.tool("yw_explore", json!({"query": "letters"}));
            assert_eq!(answer.ok()["found"], "yes");
            assert!(guided.runs());
            if hold < HOLDS {
                let release = json!({"name": "worktree1"});
                tools.tool("yw_worktree_release", release).ok();
            }
        }
        tools.terminate();
        let deadline = Instant::now() + Duration::from_secs(10);
        while guided.runs() {
            assert!(Instant::now() < deadline, "the program outlived the signal");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}
