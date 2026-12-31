//! `yw admin invite` and `yw admin member role`: a person joins by the link that was printed, and an
//! admin gives them another role.

use crate::support::{Setup, json, status, text};

#[test]
fn the_link_an_admin_is_given_lets_one_person_join_with_the_role_it_names() {
    let setup = Setup::new();
    let made = setup.run("alice", &["admin", "invite", "--role", "admin"]);
    let said = text(&made.stderr);
    assert_eq!(status(&made), 0, "{said}");
    assert!(
        said.contains(
            "lets one person join the project acme as an admin until 2026-03-09 09:00 UTC."
        ),
        "{said}"
    );
    let printed = text(&made.stdout);
    let link = printed.trim_end();
    assert!(!said.contains(link), "the link is on standard output alone");

    let carol = setup.server.join(link, "carol").unwrap();
    assert_eq!(status(&setup.login(&carol, &carol.token)), 0);
    let made = setup.run("carol", &["admin", "invite", "--json"]);
    assert_eq!(status(&made), 0, "an admin invites: {}", text(&made.stderr));
    let made = json(&made);
    assert_eq!(made["invitation"]["role"], "member");
    assert_eq!(made["mail"], serde_json::Value::Null);
    setup
        .server
        .join(made["link"].as_str().unwrap(), "dave")
        .unwrap();
    assert!(setup.server.join(link, "erin").is_err(), "one person");
}

#[test]
fn removing_an_admin_says_how_many_of_their_invitations_went_with_them() {
    let setup = Setup::new();
    let made = setup.run("alice", &["admin", "invite", "--role", "admin"]);
    let carol = setup.server.join(text(&made.stdout).trim_end(), "carol");
    let carol = carol.unwrap();
    assert_eq!(status(&setup.login(&carol, &carol.token)), 0);
    assert_eq!(status(&setup.run("carol", &["admin", "invite"])), 0);
    let removed = setup.run("alice", &["admin", "member", "remove", "carol"]);
    let said = text(&removed.stdout);
    assert!(
        said.contains("1 open invitation(s) of theirs were withdrawn."),
        "{said}"
    );
}

#[test]
fn an_invitation_goes_by_mail_where_the_server_sends_mail() {
    let setup = Setup::with_channels();
    let asked = ["admin", "invite", "--email", "erin@example.com"];
    let made = setup.run("alice", &asked);
    let said = text(&made.stderr);
    assert_eq!(status(&made), 0, "{said}");
    assert!(
        said.contains("Its link went to erin@example.com by mail."),
        "{said}"
    );
    let mails = setup.server.mails();
    assert_eq!(mails.len(), 1);
    assert_eq!(mails[0].to, ["erin@example.com"]);
    let listed = text(&setup.run("alice", &["admin", "invite", "list"]).stdout);
    assert!(listed.contains("mailed to erin@example.com"), "{listed}");

    let refused = Setup::new().run("alice", &asked);
    assert_eq!(status(&refused), 1, "{}", text(&refused.stderr));
    assert!(text(&refused.stdout).is_empty(), "no invitation is made");
}

#[test]
fn a_withdrawn_invitation_is_listed_as_that_and_its_link_is_dead() {
    let setup = Setup::new();
    let invite = |args: &[&str]| setup.run("alice", &[&["admin", "invite"], args].concat());
    let list = || text(&invite(&["list"]).stdout);
    // Its number, and its link.
    let made = || {
        let made = json(&invite(&["--json"]));
        let link = made["link"].as_str().unwrap().to_owned();
        (made["invitation"]["id"].to_string(), link)
    };
    assert_eq!(list(), "The project has no invitations.\n");
    let (id, link) = made();
    assert_eq!(
        list(),
        format!("#{id} as a member, open until 2026-03-09 09:00 UTC; made by alice\n")
    );
    let withdrawn = invite(&["withdraw", &id]);
    assert_eq!(
        text(&withdrawn.stdout),
        format!("Invitation #{id} is withdrawn: nobody joins by its link.\n")
    );
    assert_eq!(
        list(),
        format!("#{id} as a member, withdrawn on 2026-03-02 09:00 UTC; made by alice\n")
    );
    assert!(setup.server.join(&link, "carol").is_err());

    let (used, link) = made();
    setup.server.join(&link, "carol").unwrap();
    let late = invite(&["withdraw", &format!("#{used}")]);
    assert_eq!(
        text(&late.stdout),
        format!(
            "Invitation #{used} was not withdrawn, because it was open no more: used by carol on 2026-03-02 09:00 UTC.\n"
        )
    );
    assert_eq!(status(&invite(&["withdraw", "999"])), 1);
}

#[test]
fn an_admin_gives_a_person_another_role_unless_somebody_did_meanwhile() {
    let setup = Setup::new();
    let gives = |who: &str, handle: &str, role: &str| {
        setup.run(who, &["admin", "member", "role", handle, role])
    };
    let admin = gives("alice", "bob", "admin");
    assert_eq!(
        text(&admin.stdout),
        "bob is an admin of the project now.\n",
        "{}",
        text(&admin.stderr)
    );
    let made = setup.run("bob", &["admin", "invite"]);
    assert_eq!(status(&made), 0, "{}", text(&made.stderr));
    let member = gives("alice", "bob", "member");
    assert_eq!(
        text(&member.stdout),
        "bob is a member of the project now, and no admin. 1 open invitation(s) of theirs were withdrawn, because only an admin invites.\n"
    );
    assert_eq!(status(&gives("bob", "alice", "member")), 1);
    assert_eq!(
        status(&gives("alice", "alice", "member")),
        1,
        "the last admin"
    );
    let nobody = gives("alice", "erin", "admin");
    assert_eq!(status(&nobody), 1);
    assert!(
        text(&nobody.stderr).contains("no member erin"),
        "{}",
        text(&nobody.stderr)
    );

    let mut first = setup.process_as("alice", &setup.elsewhere());
    first.args(["admin", "member", "role", "bob", "admin"]);
    setup.server.meanwhile("GET", "/v1/members", move || {
        assert!(first.output().unwrap().status.success());
    });
    let late = gives("alice", "bob", "member");
    let said = text(&late.stderr);
    assert_eq!(status(&late), 1, "{}", text(&late.stdout));
    assert!(said.contains("meanwhile"), "{said}");
}
