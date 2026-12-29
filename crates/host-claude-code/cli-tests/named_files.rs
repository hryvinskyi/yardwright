//! The names of files that the machine of a member offers while they write.

use super::setups::answer;
use super::*;

/// The files that the machine names for the run `key`.
fn of_the_run(browser: &Browser, key: &str) -> Value {
    asked_of(browser, key, &json!({"want": "files"}))["files"].clone()
}

/// The files that the machine names of the checkout it listens in.
fn of_the_checkout(browser: &Browser, ask: &Value) -> Value {
    answer(browser, ask)["files"].clone()
}

#[test]
fn files_are_named_from_the_tree_of_a_run_while_it_is_there_and_else_from_the_checkout() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    write(&lab.api, "gone.rs", "");
    write(&lab.api, ".gitignore", ".env\n");
    git(&lab.api, &["add", "."]);
    git(&lab.api, &["commit", "-q", "-m", "More"]);
    let (item, _) = new_item(&lab, 260);
    let key = at_work(&lab, &item);
    let tree = tree(&lab, &key);
    write(&tree, "notes/round.md", "");
    write(&tree, ".env", "");
    fs::remove_file(tree.join("gone.rs")).unwrap();
    write(&lab.api, "draft.md", "");
    let _listener = Listener::start(&lab, &[]);
    let browser = browser(&lab);

    let of_its_tree = json!({
        "names": ["notes/round.md", "refund.rs", ".gitignore", ".yw.toml"], "whole": true,
    });
    assert_eq!(of_the_run(&browser, &key), of_its_tree);
    let in_the_checkout = json!({
        "names": ["draft.md", ".gitignore", "gone.rs", ".yw.toml", "refund.rs"], "whole": true,
    });
    let every = json!({"want": "files"});
    assert_eq!(of_the_checkout(&browser, &every), in_the_checkout);
    let refunds = of_the_checkout(&browser, &json!({"want": "files", "sought": "REFUND"}));
    assert_eq!(refunds, json!({"names": ["refund.rs"], "whole": true}));

    // The agent puts a repository of its own in the place of the one its tree belongs to.
    let (own, aside) = (tree.join(".git"), tree.join(".git-aside"));
    let (program, ran) = (lab.bin.join("watches"), lab.bin.join("watches-ran"));
    write(
        &lab.bin,
        "watches",
        &format!("#!/bin/sh\necho >> {}\n", ran.display()),
    );
    let runs = Command::new("chmod").arg("+x").arg(&program).status();
    assert!(runs.unwrap().success());
    fs::rename(&own, &aside).unwrap();
    git(&tree, &["init", "-q"]);
    git(
        &tree,
        &["config", "core.fsmonitor", program.to_str().unwrap()],
    );
    assert_eq!(of_the_run(&browser, &key), in_the_checkout);
    assert!(!ran.exists());
    fs::remove_dir_all(&own).unwrap();
    fs::rename(&aside, &own).unwrap();

    let stopped = lab.yw(&["run", "stop", &key]);
    assert!(stopped.status.success(), "{}", text(&stopped.stderr));
    assert!(!tree.exists());
    assert_eq!(of_the_run(&browser, &key), in_the_checkout);
}
