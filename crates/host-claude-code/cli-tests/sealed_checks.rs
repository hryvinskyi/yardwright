//! A machine that is asked, under the seal, to look itself over.

use super::*;

const CHECK: &str = r#"{"about":"check"}"#;

/// The first part of `found` that is `named`.
fn part<'f>(found: &'f Value, named: &str) -> &'f Value {
    let parts = found["check"]["parts"].as_array().unwrap();
    let is_it = |one: &&Value| one["part"] == named;
    parts
        .iter()
        .find(is_it)
        .unwrap_or_else(|| panic!("no {named}: {found}"))
}

#[test]
fn a_machine_that_looks_itself_over_gives_the_reasons_of_the_preflight_to_whoever_has_its_code() {
    let lab = lab(true);
    let (_listener, code) = taking_commands(&lab);
    let browser = browser(&lab);
    assert_eq!(control(&browser)["listeners"][0]["ends_and_checks"], true);
    let page = Page::typed(&browser, &code);

    let found = page.asks(CHECK);
    for (named, standing) in [
        ("sign_in", "fit"),
        ("hooks", "fit"),
        ("settings", "fit"),
        ("program", "fit"),
        ("forge_sign_in", "fit"),
        ("agent", "fit"),
        ("agents_at_work", "unseen"),
        ("checks", "unseen"),
        ("pool", "fit"),
    ] {
        assert_eq!(
            part(&found, named)["standing"],
            standing,
            "{named}: {found}"
        );
    }

    let is_wrong = "[run]\nimplementer = 'claude-code'\nblue_heron = 1\n";
    fs::write(settings(&lab), is_wrong).unwrap();
    let preflight = lab.yw(&["run", "preflight", "--json"]).stdout;
    let preflight: Value = serde_json::from_slice(&preflight).unwrap();
    let why = &preflight["settings"]["why"];
    assert!(why.as_str().unwrap().contains("blue_heron"), "{preflight}");
    let (number, ask) = page.sealed(CHECK);
    let passed_on = answer(&browser, &ask);
    assert!(!passed_on.to_string().contains("blue_heron"));
    let found = page.opened(&number, &passed_on);
    let told = json!({"part": "settings", "standing": "amiss", "why": why});
    assert_eq!(part(&found, "settings"), &told);
}

#[test]
fn hooks_that_are_switched_off_for_other_agents_stop_no_run() {
    let lab = lab(true);
    let (_listener, code) = taking_commands_with(&lab, &[("YW_OFF", "1")]);
    let browser = browser(&lab);
    let found = Page::typed(&browser, &code).asks(CHECK);
    assert_eq!(part(&found, "hooks")["standing"], "absent", "{found}");
}
