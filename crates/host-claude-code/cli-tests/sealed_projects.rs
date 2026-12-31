//! The project of a machine's checkout, looked at and taken into the run settings by a page that seals with
//! the code of its terminal.

use super::*;

const LOOK: &str = r#"{"about":"project","want":"read"}"#;

/// The checkout with a project that proposes two checks, and without run settings.
fn without_settings() -> Lab {
    let lab = lab(true);
    fs::remove_file(settings(&lab)).unwrap();
    propose(&lab, &["lint", "test"]);
    lab
}

/// Has the project of the checkout name these scripts.
fn propose(lab: &Lab, scripts: &[&str]) {
    let scripts: serde_json::Map<_, _> = scripts
        .iter()
        .map(|name| ((*name).to_owned(), json!("true blue-heron")))
        .collect();
    let package = json!({ "scripts": scripts });
    fs::write(lab.api.join("package.json"), package.to_string()).unwrap();
}

/// The change `key` of whoever was shown `seen`, by which both checks of the project are taken.
fn taking_both(key: &str, seen: &Value) -> String {
    taking_both_despite(key, seen, &[])
}

/// As [`taking_both`], by whoever makes the change `despite` these runs.
fn taking_both_despite(key: &str, seen: &Value, despite: &[&str]) -> String {
    let [lint, test] = ["check:.:npm:lint", "check:.:npm:test"];
    let ask = json!({
        "about": "project", "want": "change", "key": key, "seen": seen["digest"],
        "wanted": {"proposals": {lint: "take", test: "take"}}, "despite": despite,
    });
    ask.to_string()
}

/// The names of the checks that the page is told the machine has.
fn checks(page: &Page<'_>) -> Vec<String> {
    let told = page.reads();
    let rows = told["commands"]["stands"]["checks"]["rows"].as_array();
    let rows = rows.unwrap_or_else(|| panic!("{told}")).iter();
    rows.map(|row| row["name"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn a_checkout_without_run_settings_gets_them_from_the_browser_and_offers_its_agents_at_once() {
    let lab = without_settings();
    let (mut listener, code) = taking_commands(&lab);
    let browser = browser(&lab);
    let usual = || control(&browser)["listeners"][0]["agents"][0].clone();
    let why = usual()["why"].clone();
    assert_eq!(why, "This checkout has no run settings yet.");
    let page = Page::typed(&browser, &code);
    assert_eq!(page.reads(), json!({"commands": {"closed": "no_file"}}));
    let printed = listener.printed().clone();
    assert_eq!(
        printed.matches("no run settings yet").count(),
        1,
        "{printed}"
    );
    assert!(!printed.contains("yw init"), "{printed}");

    let (number, ask) = page.sealed(LOOK);
    let passed_on = answer(&browser, &ask);
    assert!(!passed_on.to_string().contains("heron"), "{passed_on}");
    let told = page.opened(&number, &passed_on);
    let seen = &told["project"]["stands"];
    assert_eq!(seen["has_settings"], false, "{told}");
    assert_eq!(seen["proposals"].as_array().unwrap().len(), 2, "{told}");
    let base = json!({"why": {"unknown": "origin"}, "begins": "origin/main"});
    assert_eq!(seen["base"], json!({ "unsaid": base }), "{told}");

    let taken = page.asks(&taking_both("take-1", seen));
    let stands = &taken["project"]["stands"];
    assert_eq!(stands["made"], json!(["take-1"]), "{taken}");
    let mut named = checks(&page);
    named.sort_unstable();
    assert_eq!(named, ["lint", "test"]);
    until("the board knows", || usual()["why"] == Value::Null);
    let said = listener.says("The run settings of this checkout were made in the browser");
    assert!(!said.contains("npm run"), "{said}");

    // Whoever heard nothing of it asks again, and it is not made again.
    let written = says(&lab);
    let again = page.asks(&taking_both("take-1", seen));
    assert_eq!(again["project"]["stands"]["made"], json!(["take-1"]));
    assert_eq!(says(&lab), written);
}

#[test]
fn only_whoever_may_give_a_checkout_its_run_settings_from_the_browser_listens_without_any() {
    let lab = without_settings();
    let (code, _, errors) = Listener::begin(&lab, &[]).ended();
    assert_eq!(code, Some(2), "{errors}");
    assert!(errors.contains("yw init"), "{errors}");

    fs::write(settings(&lab), "[run]\nblue_heron = 1\n").unwrap();
    let options = ["--commands-from-browser"];
    let (code, _, errors) = Listener::begin_at_a_terminal(&lab, &options, &[]).ended();
    assert_eq!(code, Some(2), "{errors}");
    assert!(errors.contains("run.toml is not valid"), "{errors}");
}

#[test]
fn a_checkout_that_no_page_can_give_run_settings_does_not_listen_without_any() {
    let lab = without_settings();
    let bare = lab.root.path().join("api.git");
    let beside = lab.root.path().join("beside");
    fs::rename(lab.api.join(".git"), &bare).unwrap();
    git(&bare, &["config", "core.bare", "true"]);
    let added = ["worktree", "add", "--detach", beside.to_str().unwrap()];
    git(&bare, &added);
    fs::rename(beside.join(".git"), lab.api.join(".git")).unwrap();

    let options = ["--commands-from-browser"];
    let (code, printed, errors) = Listener::begin_at_a_terminal(&lab, &options, &[]).ended();
    assert_eq!(code, Some(2), "{printed}{errors}");
    assert!(errors.contains("this one has none"), "{errors}");
}

#[test]
fn a_run_that_waits_is_named_before_the_project_changes_its_checks_and_then_holds_nothing_up() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    fs::write(lab.bin.join("ask-implement"), "").unwrap();
    let waits = Lab::key(&lab.yw(&["run", &lab.item(253, "Round the bill")]));
    propose(&lab, &["lint", "test"]);
    let before = says(&lab);
    let (_listener, code) = taking_commands(&lab);
    let browser = browser(&lab);
    let page = Page::typed(&browser, &code);
    let seen = &page.asks(LOOK)["project"]["stands"];
    let held_up = page.asks(&taking_both("take-1", seen));
    assert_eq!(held_up["project"], at_work_are(&[(&waits, "compares")]));
    assert_eq!(says(&lab), before);

    let made = page.asks(&taking_both_despite("take-2", seen, &[&waits]));
    assert_eq!(
        made["project"]["stands"]["made"],
        json!(["take-2"]),
        "{made}"
    );
    assert!(says(&lab).starts_with(&before));
    assert_ne!(says(&lab), before);
}

#[test]
fn what_changed_since_a_page_was_shown_the_project_is_shown_anew_and_nothing_is_written() {
    let lab = without_settings();
    let (_listener, code) = taking_commands(&lab);
    let browser = browser(&lab);
    let page = Page::typed(&browser, &code);
    let answers = settings(&lab).with_file_name("init.toml");
    let look = || page.asks(LOOK)["project"]["stands"].clone();
    let told_anew = |key: &str, seen: &Value| {
        let told = page.asks(&taking_both(key, seen));
        let changed = told["project"]["refused"]["changed"].clone();
        assert!(changed.is_object(), "{told}");
        assert_ne!(changed["digest"], seen["digest"]);
        changed
    };

    let seen = look();
    propose(&lab, &["lint", "test", "typecheck"]);
    let seen = told_anew("take-1", &seen);
    assert_eq!(seen["proposals"].as_array().unwrap().len(), 3);
    assert!(!settings(&lab).exists() && !answers.exists());

    let own = "[[run.checks]]\nname = 'own'\ncommand = 'true'\n";
    fs::write(settings(&lab), own).unwrap();
    let seen = told_anew("take-2", &seen);
    assert_eq!(seen["has_settings"], true);
    assert_eq!(says(&lab), own);
    assert!(!answers.exists());

    let leaving = json!({
        "about": "project", "want": "change", "key": "take-3", "seen": seen["digest"],
        "wanted": {"proposals": {"check:.:npm:typecheck": "leave"}},
    });
    let left = page.asks(&leaving.to_string());
    assert_eq!(left["project"]["stands"]["has_settings"], true, "{left}");
    let [had, answered] = [says(&lab), fs::read_to_string(&answers).unwrap()];
    told_anew("take-4", &seen);
    assert_eq!(says(&lab), had);
    assert_eq!(fs::read_to_string(&answers).unwrap(), answered);
}
