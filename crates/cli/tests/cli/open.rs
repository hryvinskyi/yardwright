//! `yw open`: whom the link signs in that the browser is given, and who else gets to see it.

use std::fs::{self, File, Permissions};
use std::io::Read as _;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use nix::pty::openpty;

use yw_test_server::Entered;

use crate::support::{Setup, json, status, text};

/// The program by which this system opens an address.
const OPENER: &str = if cfg!(target_os = "macos") {
    "open"
} else {
    "xdg-open"
};

/// The variables that say whether a browser opened here is in the person's sight.
const SIGHT: [&str; 4] = [
    "SSH_CONNECTION",
    "DISPLAY",
    "WAYLAND_DISPLAY",
    "WSL_DISTRO_NAME",
];

/// The file the stand-in opener writes the address to.
fn opened(setup: &Setup) -> PathBuf {
    setup.root.path().join("opened")
}

/// `yw open <args>` as bob at a machine whose opener is a stand-in that writes the address down and ends
/// with `ends`.
fn at_a_desk(setup: &Setup, ends: u8, args: &[&str]) -> Command {
    let bin = setup.root.path().join("bin");
    fs::create_dir_all(&bin).unwrap();
    let opener = bin.join(OPENER);
    if !opener.exists() {
        let script =
            "#!/bin/sh\nprintf '%s' \"$1\" > \"$OPENED\"\necho \"opens $1\"\nexit \"$ENDS\"\n";
        fs::write(&opener, script).unwrap();
        fs::set_permissions(&opener, Permissions::from_mode(0o755)).unwrap();
    }
    let mut yw = away(setup, args);
    yw.env("PATH", in_front(&bin))
        .env("OPENED", opened(setup))
        .env("ENDS", ends.to_string());
    yw.env_remove("SSH_CONNECTION");
    yw
}

/// `yw open <args>` as bob, who came over SSH to a machine with a display of its own, where they would see
/// no browser that opens.
fn away(setup: &Setup, args: &[&str]) -> Command {
    let mut yw = setup.process_as("bob", &setup.elsewhere());
    yw.arg("open").args(args).stdin(Stdio::null());
    for name in SIGHT {
        yw.env_remove(name);
    }
    yw.env("SSH_CONNECTION", "192.0.2.7 50022 192.0.2.8 22")
        .env("DISPLAY", ":0");
    yw
}

fn in_front(bin: &Path) -> String {
    format!("{}:{}", bin.display(), std::env::var("PATH").unwrap())
}

/// What the command printed anywhere.
fn said(out: &Output) -> String {
    format!("{}{}", text(&out.stdout), text(&out.stderr))
}

#[test]
fn the_browser_is_given_a_link_that_signs_in_the_same_member_and_nobody_else_sees_it() {
    let setup = Setup::new();
    let made = json(&setup.run("alice", &["new", "Refund rounding", "--json"]));
    let item = made["item"]["id"].to_string();
    let window = format!("/ui/kanban/items/{item}");
    for (args, page) in [(&[][..], "/ui/kanban"), (&[item.as_str()], &window)] {
        let out = at_a_desk(&setup, 0, args).output().unwrap();
        assert_eq!(status(&out), 0, "{}", said(&out));
        assert!(!said(&out).contains("yw_"), "{}", said(&out));
        let link = fs::read_to_string(opened(&setup)).unwrap();
        let entered = setup.server.enter(&link).unwrap();
        let expected = Entered {
            handle: "bob".to_owned(),
            page: page.to_owned(),
        };
        assert_eq!(entered, expected);
    }
    let out = at_a_desk(&setup, 0, &["--json"]).output().unwrap();
    assert_eq!(json(&out)["member"], "bob");
    assert_eq!(json(&out)["link"], serde_json::Value::Null);
}

#[test]
fn a_link_that_no_browser_takes_is_shown_to_no_program() {
    let setup = Setup::new();
    let issued = || setup.server.requests_to("/v1/sign-in-tickets");
    for (mut yw, code) in [
        (away(&setup, &[]), "no_browser"),
        (at_a_desk(&setup, 0, &["--print"]), "not_a_terminal"),
    ] {
        let out = yw.arg("--json").output().unwrap();
        assert_eq!(status(&out), 2);
        assert_eq!(json(&out)["error"]["code"], code);
        assert_eq!(issued(), 0, "no link is made for nobody");
        assert!(!opened(&setup).exists());
    }
    let out = at_a_desk(&setup, 1, &[]).output().unwrap();
    assert_eq!(status(&out), 2);
    assert_eq!(issued(), 1);
    assert!(opened(&setup).exists(), "the program was asked, and failed");
    assert!(!said(&out).contains("yw_"), "{}", said(&out));
}

#[test]
fn an_item_that_is_not_there_is_refused_before_anything_opens() {
    let setup = Setup::new();
    for missing in ["999", "gh:acme/api#42"] {
        let out = at_a_desk(&setup, 0, &[missing, "--json"]).output().unwrap();
        assert_eq!(status(&out), 1, "{missing}");
        assert_eq!(json(&out)["error"]["code"], "not_found", "{missing}");
        assert!(!opened(&setup).exists(), "{missing}");
    }
}

#[test]
fn a_person_at_a_terminal_reads_the_link_where_no_browser_opens() {
    let setup = Setup::new();
    let terminal = openpty(None, None).unwrap();
    let mut child = away(&setup, &[]).stdout(terminal.slave).spawn().unwrap();
    let mut shown = Vec::new();
    // A terminal that nobody holds open any more ends in an error on some systems, and what was read
    // until then stays.
    let _ = File::from(terminal.master).read_to_end(&mut shown);
    assert!(child.wait().unwrap().success());
    let shown = text(&shown);
    let link = shown.lines().find(|line| line.contains("/ui/enter?"));
    let entered = setup.server.enter(link.unwrap().trim_end()).unwrap();
    assert_eq!(entered.handle, "bob");
}

#[test]
fn an_older_server_is_said_to_be_that_with_the_page_to_sign_in_on() {
    let setup = Setup::new();
    setup.server.omit_route_once("POST", "/v1/sign-in-tickets");
    let out = at_a_desk(&setup, 0, &[]).output().unwrap();
    assert_eq!(status(&out), 3);
    let sign_in = format!("open {}/ui/login and paste", setup.server.url());
    assert!(text(&out.stderr).contains(&sign_in), "{}", said(&out));
}
