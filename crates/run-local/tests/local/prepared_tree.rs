use std::fs;

use yw_run_local::{StartBranch, TreeStart};

use crate::trees::{Bench, branch, git};

#[test]
fn a_managed_worktree_branches_from_the_refreshed_base_and_keeps_local_work_safe() {
    let bench = Bench::new();
    let name = branch();
    let start = TreeStart {
        base: "origin/main",
        branch: StartBranch::Free {
            name: &name,
            from: None,
        },
        is_pushed: true,
    };
    let prepared = bench.dir.path().join("prepared");
    git(
        &bench.checkout,
        &[
            "worktree",
            "add",
            "-q",
            "--detach",
            prepared.to_str().unwrap(),
            "main",
        ],
    );
    let initial = git(&prepared, &["rev-parse", "HEAD"]);
    fs::write(prepared.join("scratch.txt"), "local work").unwrap();
    assert!(bench.trees.use_prepared(&prepared, &start).is_err());
    assert_eq!(
        fs::read_to_string(prepared.join("scratch.txt")).unwrap(),
        "local work"
    );
    assert_eq!(git(&prepared, &["rev-parse", "HEAD"]), initial);
    fs::remove_file(prepared.join("scratch.txt")).unwrap();

    fs::write(
        bench.remote.join("refund.rs"),
        "fn refund() { charge(0) }\n",
    )
    .unwrap();
    git(&bench.remote, &["commit", "-qam", "Second"]);
    let newest = git(&bench.remote, &["rev-parse", "HEAD"]);
    let place = bench.trees.use_prepared(&prepared, &start).unwrap();
    assert_eq!(place.tree, prepared);
    assert_eq!(git(&prepared, &["rev-parse", "HEAD"]), newest);
    assert_eq!(place.base.as_str(), newest);
    assert_eq!(
        git(&prepared, &["branch", "--show-current"]),
        branch().as_str()
    );
    assert!(bench.trees.use_prepared(&bench.checkout, &start).is_err());
    assert_eq!(git(&bench.checkout, &["branch", "--show-current"]), "main");
}
