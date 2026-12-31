//! `yw login` and `yw whoami`, and which token a checkout signs in with.

use yw_domain::member::Role;
use yw_test_server::unreachable;

use crate::support::{API_REMOTE, Setup, json, make_checkout, status, text};

#[test]
fn login_stores_the_token_for_its_project_and_whoami_reads_it_back() {
    let setup = Setup::new();
    let file = setup
        .home(&setup.bob)
        .join("config")
        .join("credentials.toml");
    let stored = std::fs::read_to_string(&file).unwrap();
    assert!(stored.contains("project = \"acme\""), "{stored}");
    assert!(stored.contains(&setup.server.url()), "{stored}");
    assert!(
        stored.contains(&format!("token = \"{}\"", setup.bob.token))
            && !stored.contains("keychain"),
        "without --keychain the token is in the private file and the OS store is never named: {stored}"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&file).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }

    let out = setup
        .yw(&setup.bob, &setup.elsewhere())
        .args(["whoami", "--json"])
        .output()
        .unwrap();
    assert_eq!(status(&out), 0);
    let answer = json(&out);
    assert_eq!(answer["member"]["handle"], "bob");
    assert_eq!(answer["project"], "acme");
    assert_eq!(answer["server"], setup.server.url());

    let api = setup.checkout("api", Some("api"), API_REMOTE);
    let out = setup.yw(&setup.bob, &api).arg("whoami").output().unwrap();
    assert_eq!(status(&out), 0);
    let line = text(&out.stdout);
    assert!(
        line.contains("bob") && line.contains("repository api"),
        "{line}"
    );
}

#[test]
fn only_a_person_is_led_to_the_board() {
    let setup = Setup::new();
    let importer = setup
        .server
        .member(&setup.alice, "importer", Role::Importer)
        .unwrap();
    for (who, is_led) in [(&setup.bob, true), (&importer, false)] {
        let out = setup.login(who, &who.token);
        assert_eq!(status(&out), 0);
        let said = text(&out.stdout);
        assert_eq!(said.contains("yw open"), is_led, "{}: {said}", who.handle);
    }
}

#[test]
fn a_server_on_this_computer_is_asked_itself_whatever_proxy_the_environment_names() {
    let setup = Setup::new();
    let proxy = unreachable().unwrap();
    let mut yw = setup.yw(&setup.bob, &setup.elsewhere());
    for name in ["HTTP_PROXY", "http_proxy", "ALL_PROXY"] {
        yw.env(name, &proxy);
    }
    let out = yw.env_remove("NO_PROXY").arg("whoami").output().unwrap();
    assert_eq!(status(&out), 0);
}

#[test]
fn a_refused_token_is_not_stored() {
    let setup = Setup::new();
    let out = setup.login(&setup.bob, "yw_this_token_signs_in_nobody_at_all");
    assert_eq!(status(&out), 1);
    assert!(text(&out.stderr).contains("refused this token"));
    let empty = setup.login(&setup.bob, "  ");
    assert_eq!(status(&empty), 2);
}

#[test]
fn a_token_of_another_project_is_refused_in_this_checkout() {
    let setup = Setup::new();
    let other = setup.server.project("globex", "gus").unwrap();
    let dir = setup.root.path().join("acme-api");
    make_checkout(&dir, &setup.server.url(), "acme", Some("api"), API_REMOTE);

    let out = setup
        .yw(&setup.bob, &dir)
        .args(["login"])
        .write_stdin(other.token.clone())
        .output()
        .unwrap();
    assert_eq!(status(&out), 2);
    let stderr = text(&out.stderr);
    assert!(
        stderr.contains("'acme'") && stderr.contains("'globex'"),
        "{stderr}"
    );

    let out = setup
        .yw(&setup.bob, &dir)
        .env("YW_TOKEN", &other.token)
        .arg("status")
        .output()
        .unwrap();
    assert_eq!(status(&out), 2);
    let stderr = text(&out.stderr);
    assert!(
        stderr.contains("'acme'") && stderr.contains("'globex'"),
        "{stderr}"
    );
}

#[test]
fn one_person_in_two_projects_on_one_server_keeps_both_tokens() {
    let setup = Setup::new();
    let globex_admin = setup.server.project("globex", "gus").unwrap();
    let bob_in_globex = setup
        .server
        .member(&globex_admin, "bob", Role::Member)
        .unwrap();
    let globex = setup.root.path().join("globex");
    make_checkout(&globex, &setup.server.url(), "globex", None, API_REMOTE);
    let out = setup
        .yw(&setup.bob, &globex)
        .arg("login")
        .write_stdin(bob_in_globex.token.clone())
        .output()
        .unwrap();
    assert_eq!(status(&out), 0);

    let acme = setup.checkout("api", Some("api"), API_REMOTE);
    for (dir, project) in [(&acme, "acme"), (&globex, "globex")] {
        let out = setup
            .yw(&setup.bob, dir)
            .args(["whoami", "--json"])
            .output()
            .unwrap();
        assert_eq!(status(&out), 0);
        assert_eq!(json(&out)["project"], project);
    }
    let outside = setup
        .yw(&setup.bob, &setup.elsewhere())
        .arg("whoami")
        .output()
        .unwrap();
    assert_eq!(status(&outside), 2);
}

#[test]
fn a_project_with_no_stored_token_says_how_to_sign_in() {
    let setup = Setup::new();
    let dir = setup.root.path().join("unknown");
    make_checkout(&dir, &setup.server.url(), "initech", None, API_REMOTE);
    let out = setup.yw(&setup.bob, &dir).arg("status").output().unwrap();
    assert_eq!(status(&out), 2);
    assert!(text(&out.stderr).contains("yw login"));
}

#[test]
fn the_older_name_of_the_configuration_directory_is_read_and_named_once() {
    let setup = Setup::new();
    let empty_home = setup.root.path().join("empty-home");
    std::fs::create_dir_all(&empty_home).unwrap();
    let out = setup
        .yw(&setup.bob, &setup.elsewhere())
        .env_remove("YW_CONFIG_DIR")
        .env("DIBS_CONFIG_DIR", setup.home(&setup.bob).join("config"))
        .env("HOME", &empty_home)
        .env("XDG_CONFIG_HOME", &empty_home)
        .args(["whoami", "--json"])
        .output()
        .unwrap();
    let stderr = text(&out.stderr);
    assert_eq!(status(&out), 0, "{stderr}");
    assert_eq!(json(&out)["member"]["handle"], "bob");
    assert_eq!(
        stderr.matches("DIBS_CONFIG_DIR").count(),
        1,
        "the older name is said once: {stderr}"
    );
    assert!(
        stderr.contains("DIBS_CONFIG_DIR is read as YW_CONFIG_DIR"),
        "{stderr}"
    );
}
