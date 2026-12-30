//! `yw admin project` and `yw items --all --csv`: how the project looks, another project beside it, one
//! that is to be deleted, and all of its items as a table; and what each command says to a server from
//! before it.

use std::process::Stdio;

use serde_json::json;

use crate::support::{API_REMOTE, Setup, json, make_checkout, status, text};

#[test]
fn an_admin_changes_only_what_they_name_of_how_the_project_looks() {
    let setup = Setup::new();
    let set = |args: &[&str]| setup.run("alice", &[&["admin", "project", "set"], args].concat());
    let both = set(&["--name", "Widgets shop", "--colour", "green"]);
    assert_eq!(
        text(&both.stdout),
        "The project acme is called \"Widgets shop\", and its colour is green.\n",
        "{}",
        text(&both.stderr)
    );
    let recoloured = json(&set(&["--colour", "red", "--json"]));
    assert_eq!(recoloured, json!({"name": "Widgets shop", "colour": "red"}));
    let unnamed = json(&set(&["--name", " ", "--json"]));
    assert_eq!(unnamed, json!({"name": null, "colour": "red"}));
    assert_eq!(status(&set(&[])), 2, "it names nothing to change");
}

#[test]
fn a_new_projects_token_piped_into_login_signs_its_admin_in() {
    let setup = Setup::new();
    // Whoever is signed in to two projects of a server says by the folder which one they mean.
    let here = setup.checkout("api", None, API_REMOTE);
    let made = |who: &str| {
        let mut making = setup.process_as(who, &here);
        making.args(["admin", "project", "new", "globex", "--name", "Globex"]);
        making.stdout(Stdio::piped()).stderr(Stdio::piped());
        making.spawn().unwrap()
    };
    let mut making = made("alice");
    let login = setup
        .process_as("alice", &setup.elsewhere())
        .args(["login", "--server", &setup.server.url()])
        .stdin(Stdio::from(making.stdout.take().unwrap()))
        .output()
        .unwrap();
    let said = text(&making.wait_with_output().unwrap().stderr);
    assert_eq!(status(&login), 0, "{said}");
    assert!(
        said.contains("Made the project globex") && said.contains("shown only this once"),
        "{said}"
    );
    let checkout = setup.root.path().join("globex");
    make_checkout(&checkout, &setup.server.url(), "globex", None, API_REMOTE);
    let mut set = setup.yw(&setup.alice, &checkout);
    let look = set
        .args(["admin", "project", "set", "--colour", "blue", "--json"])
        .output()
        .unwrap();
    assert_eq!(json(&look), json!({"name": "Globex", "colour": "blue"}));

    let taken = made("alice").wait_with_output().unwrap();
    assert_eq!(status(&taken), 1, "{}", text(&taken.stderr));
    let no_admin = made("bob").wait_with_output().unwrap();
    assert_eq!(status(&no_admin), 1, "{}", text(&no_admin.stderr));
}

#[test]
fn a_project_that_is_to_be_deleted_says_so_and_an_admin_keeps_it() {
    let setup = Setup::new();
    let browser = setup.server.browser(&setup.alice).unwrap();
    browser
        .change("/ui/api/project/end", &json!({"slug": "acme"}))
        .unwrap();
    let new = |json: &[&str]| setup.run("bob", &[&["new", "Refund rounding"], json].concat());
    let refused = new(&["--json"]);
    assert_eq!(status(&refused), 1);
    let error = json(&refused)["error"].clone();
    assert_eq!(error["code"], "project_ends");
    assert_eq!(
        error["details"],
        json!({"at": "2026-03-09T09:00:00Z", "by": "alice"})
    );
    let kept = setup.run("alice", &["admin", "project", "keep"]);
    assert_eq!(
        text(&kept.stdout),
        "The project acme is not to be deleted, and takes changes.\n",
        "{}",
        text(&kept.stderr)
    );
    assert_eq!(status(&new(&[])), 0);
}

#[test]
fn every_item_is_printed_as_a_table_and_one_that_broke_off_is_a_failure() {
    let setup = Setup::new();
    let made = |title: &str| {
        let made = json(&setup.run("bob", &["new", title, "--json"]));
        made["item"]["id"].to_string()
    };
    let (closed, open) = (made("Refund, rounding"), made("Search"));
    assert_eq!(status(&setup.run("bob", &["claim", &closed])), 0);
    assert_eq!(status(&setup.run("bob", &["done", &closed])), 0);
    let table = || setup.run("bob", &["items", "--all", "--csv"]);
    let whole = table();
    assert_eq!(status(&whole), 0, "{}", text(&whole.stderr));
    let whole = text(&whole.stdout);
    let rows: Vec<&str> = whole.lines().collect();
    assert_eq!(rows.len(), 3, "{whole}");
    assert!(rows[0].contains("number,ref,title"), "{whole}");
    let first = format!("{closed},,\"Refund, rounding\"");
    assert!(rows[1].starts_with(&first), "{whole}");
    assert!(rows[2].starts_with(&format!("{open},,Search")), "{whole}");

    setup.server.break_off_once("GET", "/v1/project/items.csv");
    let broken = table();
    let (came, said) = (text(&broken.stdout), text(&broken.stderr));
    assert_eq!(status(&broken), 3, "{said}");
    assert!(!came.is_empty() && whole.starts_with(&came), "{came}");
    assert!(said.contains("not the whole table"), "{said}");

    for args in [
        &["items", "--csv"][..],
        &["items", "--all"],
        &["items", "--all", "--csv", "--mine"],
        &["items", "--all", "--csv", "--json"],
    ] {
        assert_eq!(status(&setup.run("bob", args)), 2, "{args:?}");
    }
}

#[test]
fn each_command_says_that_a_server_from_before_it_is_older() {
    let setup = Setup::new();
    let invitations = "/v1/admin/invitations";
    for (args, method, path) in [
        (&["admin", "invite"][..], "POST", invitations),
        (&["admin", "invite", "list"], "GET", invitations),
        (
            &["admin", "invite", "withdraw", "1"],
            "DELETE",
            "/v1/admin/invitations/1",
        ),
        (
            &["admin", "member", "role", "bob", "admin"],
            "PATCH",
            "/v1/admin/members/bob",
        ),
        (
            &["admin", "project", "set", "--colour", "red"],
            "PATCH",
            "/v1/admin/project",
        ),
        (
            &["admin", "project", "new", "globex"],
            "POST",
            "/v1/projects",
        ),
        (
            &["admin", "project", "keep"],
            "POST",
            "/v1/admin/project/keep",
        ),
        (&["items", "--all", "--csv"], "GET", "/v1/project/items.csv"),
    ] {
        setup.server.omit_route_once(method, path);
        let out = setup.run("alice", args);
        let said = text(&out.stderr);
        assert_eq!(status(&out), 3, "{args:?}: {said}");
        assert!(
            said.contains("is older than this client"),
            "{args:?}: {said}"
        );
    }
}
