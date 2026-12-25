//! What a member does with the notes of an item, and the news of the items they follow, through the
//! command line.

use yw_client::api::NoteRequest;
use yw_client::server_url::ServerUrl;
use yw_client::token::Token;
use yw_client::{Client, ClientOptions};
use yw_domain::ids::ItemId;

use crate::support::{API_REMOTE, Setup, json, status, text};

#[test]
fn a_note_is_changed_reacted_to_and_deleted_from_the_command_line() {
    let setup = Setup::new();
    let api = setup.checkout("api", Some("api"), API_REMOTE);
    let run = |person, args: &[&str]| setup.yw(person, &api).args(args).output().unwrap();
    let says = |person, args: &[&str]| {
        let out = run(person, args);
        assert_eq!(status(&out), 0, "{args:?}: {}", text(&out.stderr));
        text(&out.stdout).trim().to_owned()
    };
    let (alice, bob) = (&setup.alice, &setup.bob);
    let made = run(alice, &["new", "Refund rounding", "--json"]);
    let item = json(&made)["item"]["id"].to_string();
    let noted = run(bob, &["note", &item, "Half up.", "--json"]);
    let note = json(&noted)["note"]["id"].to_string();

    let theirs = run(alice, &["note", &item, "Half down.", "--edit", &note]);
    assert_ne!(status(&theirs), 0);
    assert!(
        text(&theirs.stderr).contains("Only the author of a note changes or deletes it"),
        "{}",
        text(&theirs.stderr)
    );
    let edit = ["note", &item, "Half even.", "--edit", &note];
    assert_eq!(says(bob, &edit), format!("Changed note {note} on #{item}."));
    assert_eq!(
        says(bob, &edit),
        format!("Nothing changed: note {note} on #{item} says so already.")
    );
    assert_eq!(
        says(alice, &["react", &item, &note, "agree"]),
        format!("Gave note {note} on #{item} your agree.")
    );
    says(bob, &["react", &item, &note, "agree"]);
    says(bob, &["react", &item, &note, "done"]);
    let shown = says(alice, &["item", &item]);
    assert!(
        shown.contains(&format!(
            "\n  note {note}, bob, edited: Half even.\n    agree: alice, bob; done: bob"
        )),
        "{shown}"
    );
    let undo = ["react", &item, &note, "done", "--undo"];
    assert_eq!(
        says(bob, &undo),
        format!("Took your done back from note {note} on #{item}.")
    );
    assert_eq!(
        says(bob, &undo),
        format!("Nothing changed: note {note} on #{item} had no done of yours.")
    );
    let unknown = run(bob, &["react", &item, &note, "applause"]);
    assert!(
        text(&unknown.stderr).contains("agree, done, looking or thanks"),
        "{}",
        text(&unknown.stderr)
    );

    let delete = ["note", &item, "--delete", &note];
    assert_eq!(
        says(bob, &delete),
        format!("Deleted note {note} on #{item}.")
    );
    assert_eq!(
        says(bob, &delete),
        format!("Nothing changed: #{item} has no note {note}.")
    );
    assert!(!says(alice, &["item", &item]).contains("Half even."));
    assert_ne!(
        status(&run(bob, &["note", &item])),
        0,
        "a note says something"
    );
}

#[test]
fn news_of_followed_items_is_listed_and_marked_read_from_the_command_line() {
    let setup = Setup::new();
    let api = setup.checkout("api", Some("api"), API_REMOTE);
    let run = |person, args: &[&str]| setup.yw(person, &api).args(args).output().unwrap();
    let says = |person, args: &[&str]| {
        let out = run(person, args);
        assert_eq!(status(&out), 0, "{args:?}: {}", text(&out.stderr));
        text(&out.stdout).trim().to_owned()
    };
    let (alice, bob) = (&setup.alice, &setup.bob);
    let made = |title| {
        let made = run(alice, &["new", title, "--json"]);
        json(&made)["item"]["id"].to_string()
    };
    let (item, other) = (made("Refund rounding"), made("Export totals"));
    assert_eq!(
        says(alice, &["news"]),
        "Nothing new on the items you follow."
    );

    says(bob, &["note", &item, "Half up."]);
    let line = format!(" bob wrote a note: #{item} Refund rounding");
    let listed = says(alice, &["news"]);
    assert!(listed.ends_with(&line), "{listed}");
    let marked = says(alice, &["news", "--read"]);
    assert!(
        marked.ends_with(&format!("{line}\nMarked as read.")),
        "{marked}"
    );
    assert_eq!(
        says(alice, &["news"]),
        "Nothing new on the items you follow."
    );
    let all = says(alice, &["news", "--all"]);
    assert!(all.ends_with(&format!("{line} (read)")), "{all}");
    let typed = json(&run(alice, &["news", "--all", "--json"]));
    assert_eq!(typed["news"][0]["event"]["kind"], "note_added");

    assert_eq!(
        says(alice, &["unfollow", &item]),
        format!("You no longer follow #{item}.")
    );
    says(bob, &["note", &item, "Half even."]);
    assert_eq!(
        says(alice, &["news"]),
        "Nothing new on the items you follow."
    );
    assert_eq!(
        says(alice, &["follow", &item]),
        format!("You follow #{item}: `yw news` tells you what others do to it.")
    );
    says(alice, &["unfollow", &other]);
    says(bob, &["link", &item, &other, "sibling"]);
    let linked = says(alice, &["news"]);
    let line =
        format!("linked it to another item (#{other} Export totals): #{item} Refund rounding");
    assert!(linked.ends_with(&line), "{linked}");
}

#[test]
fn a_list_of_news_cut_short_marks_only_what_it_shows_as_read() {
    let setup = Setup::new();
    let api = setup.checkout("api", Some("api"), API_REMOTE);
    let run = |args: &[&str]| setup.yw(&setup.alice, &api).args(args).output().unwrap();
    let item = json(&run(&["new", "Refund rounding", "--json"]))["item"]["id"]
        .as_u64()
        .unwrap();
    write_notes(&setup, ItemId(item), 101);

    let shown = text(&run(&["news", "--read"]).stdout);
    assert!(
        shown
            .ends_with("There is older news, which is not shown.\nMarked what is shown as read.\n"),
        "{shown}"
    );
    let left = json(&run(&["news", "--json"]));
    assert_eq!(left["news"].as_array().unwrap().len(), 1, "{left}");
}

/// Bob writes this many notes on the item.
fn write_notes(setup: &Setup, item: ItemId, count: usize) {
    let bob = Client::new(
        ServerUrl::parse(&setup.server.url()).unwrap(),
        Token::parse(&setup.bob.token).unwrap(),
        ClientOptions::default(),
    )
    .unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        for number in 0..count {
            let note = NoteRequest {
                text: format!("Note {number}"),
                publish: false,
                files: Vec::new(),
                key: None,
            };
            bob.note(item, &note).await.unwrap();
        }
    });
}
