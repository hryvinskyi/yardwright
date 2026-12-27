use yw_domain::commit::CommitSha;

use super::*;

fn path() -> TreePath {
    TreePath::parse("/home/alice/widgets-runs/r-1-open").unwrap()
}

fn open(is_ready: bool) -> OpenedTree {
    OpenedTree::Open {
        path: path(),
        at: CommitSha::parse(&"a".repeat(40)).unwrap(),
        is_ready,
        holds_changes: false,
        why: None,
    }
}

#[test]
fn a_tree_is_on_its_way_from_the_moment_its_process_was_begun() {
    let none = || OpenedTree::None { why: None };
    let closed = || OpenedTree::Closed { why: None };
    let opening = || OpenedTree::Opening { path: path() };
    let closing = || OpenedTree::Closing { path: path() };
    for (aim, written, told) in [
        (TreeAim::Open, closed(), opening()),
        (TreeAim::Open, open(false), opening()),
        (TreeAim::Open, open(true), open(true)),
        (TreeAim::Open, closing(), opening()),
        (TreeAim::Open, none(), none()),
        (TreeAim::Close, open(true), closing()),
        (TreeAim::Close, opening(), closing()),
        (TreeAim::Close, closed(), closed()),
        (TreeAim::Clear, open(true), open(true)),
    ] {
        let case = format!("{aim:?} {written:?}");
        assert_eq!(on_its_way(aim, written, path()), told, "{case}");
    }
}
