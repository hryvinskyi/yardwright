//! The project's labels through the command line and the agents' tools.

use serde_json::json;

use crate::mcp::Mcp;
use crate::support::{API_REMOTE, Setup, json as answer, status, text};

#[test]
fn a_label_is_made_put_on_an_item_changed_and_deleted_from_the_command_line() {
    let setup = Setup::new();
    let api = setup.checkout("api", Some("api"), API_REMOTE);
    let run = |args: &[&str]| setup.yw(&setup.alice, &api).args(args).output().unwrap();
    let says = |args: &[&str]| {
        let out = run(args);
        assert_eq!(status(&out), 0, "{args:?}: {}", text(&out.stderr));
        text(&out.stdout).trim().to_owned()
    };
    let refuses = |args: &[&str]| {
        let out = run(args);
        assert_ne!(status(&out), 0, "{args:?}: {}", text(&out.stdout));
        text(&out.stderr)
    };
    assert_eq!(
        says(&["label"]),
        "The project has no labels yet; `yw label <name>` makes one."
    );
    assert_eq!(says(&["label", "Bug"]), "Made the label bug (gray).");
    assert_eq!(
        says(&["label", "needs design", "--color", "violet"]),
        "Made the label needs design (violet)."
    );

    let made = run(&["new", "Refund rounding", "--label", "bug", "--json"]);
    let item = answer(&made)["item"]["id"].to_string();
    says(&["new", "Archive page"]);
    let edited = says(&[
        "edit",
        &item,
        "--label",
        "needs design",
        "--no-label",
        "bug",
        "--reason",
        "the totals are right",
    ]);
    assert_eq!(
        edited,
        format!("Changed #{item}: labels bug → needs design.")
    );
    let shown = says(&["item", &item]);
    assert!(
        shown.lines().any(|line| line == "Labels: needs design"),
        "{shown}"
    );
    let unknown = ["edit", &item, "--label", "bgu", "--reason", "a slip"];
    let refused = refuses(&unknown);
    assert!(
        refused.contains("The project has no label 'bgu'")
            && refused.contains("name one it has: bug, needs design"),
        "{refused}"
    );

    let listed = says(&["items", "--label", "needs design"]);
    assert!(listed.contains("Refund rounding") && !listed.contains("Archive page"));
    let listed = says(&["items", "--label", "bug", "--label", "None"]);
    assert!(listed.contains("Archive page") && !listed.contains("Refund rounding"));

    let reference = "gh:acme/api#7";
    let new = |labels: &str| {
        says(&[
            "new",
            reference,
            "--title",
            "Round lines",
            "--label",
            labels,
        ])
    };
    assert!(new("bug").starts_with("Created "));
    let found = new("bug");
    assert!(found.ends_with("Round lines [open]."), "{found}");
    let found = new("bug,needs design");
    assert!(
        found.ends_with(
            "[open]. It did not get the label needs design: `yw edit --label` puts it on."
        ),
        "{found}"
    );

    assert_eq!(
        says(&[
            "label",
            "needs design",
            "--rename",
            "design",
            "--colour",
            "teal"
        ]),
        "Changed the label needs design: design (teal), on 1 item."
    );
    assert_eq!(
        says(&["label", "design"]),
        "Nothing changed: design (teal), on 1 item."
    );
    let again = ["label", "needs design", "--rename", "design"];
    assert_eq!(says(&again), "Nothing changed: design (teal), on 1 item.");
    assert_eq!(
        says(&["label", "bug", "--color", "red"]),
        "Changed the label bug: bug (red), on 1 item."
    );
    assert_eq!(
        says(&["label"]),
        "bug (red), on 1 item\ndesign (teal), on 1 item"
    );
    let taken = refuses(&["label", "design", "--rename", "bug"]);
    assert!(
        taken.contains("The project has a label 'bug' already"),
        "{taken}"
    );
    assert_eq!(
        says(&["label", "design", "--delete"]),
        "The label design is deleted. It was on 1 item."
    );
    assert_eq!(
        says(&["label", "design", "--delete"]),
        "Nothing to delete: the project has no label design."
    );
    assert!(!says(&["item", &item]).contains("Labels:"));
}

#[test]
fn an_agent_lists_the_labels_and_labels_items_through_its_tools() {
    let setup = Setup::new();
    let api = setup.checkout("api", Some("api"), API_REMOTE);
    for label in ["bug", "ui"] {
        let made = setup.yw(&setup.alice, &api).args(["label", label]).output();
        assert_eq!(status(&made.unwrap()), 0);
    }
    let mut alice = Mcp::start(&setup, "alice", &api);
    let created = alice.tool(
        "yw_new",
        json!({"title": "Refund rounding", "labels": ["bug"]}),
    );
    let item = created.ok()["item"]["id"].clone();
    alice.tool("yw_new", json!({"title": "Archive page"}));

    let edit = json!({
        "key": item, "add_labels": ["ui"], "remove_labels": ["bug"], "reason": "only the look",
    });
    assert_eq!(
        alice.tool("yw_edit", edit).ok()["item"]["labels"],
        json!(["ui"])
    );
    let read = alice.tool("yw_item", json!({"key": item}));
    assert_eq!(read.ok()["context"]["labels"], json!(["ui"]));
    let mut titles = |label: &str| {
        let page = alice.tool("yw_items", json!({"label": [label]}));
        let items = page.ok()["items"].as_array().unwrap().clone();
        let titles = items.iter().map(|item| item["title"].clone());
        titles.collect::<Vec<_>>()
    };
    assert_eq!(titles("ui"), ["Refund rounding"]);
    assert_eq!(titles("none"), ["Archive page"]);

    let kept = alice.tool("yw_labels", json!({}));
    assert_eq!(
        kept.ok()["labels"],
        json!([
            {"name": "bug", "colour": "gray", "items": 0},
            {"name": "ui", "colour": "gray", "items": 1},
        ])
    );
    let wrong = alice.tool("yw_new", json!({"title": "Totals", "labels": ["a,b"]}));
    assert!(
        wrong
            .error()
            .starts_with("`labels`: the name of a label is"),
        "{}",
        wrong.text
    );
}
