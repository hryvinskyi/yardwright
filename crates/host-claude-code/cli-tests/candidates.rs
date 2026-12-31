//! What a machine that listens tells in the browser of the candidates that were checked in its terminal.

use std::fs::Permissions;
use std::os::unix::fs::PermissionsExt as _;

use super::setups::answer;
use super::*;

/// Fails where both changes are there.
pub(super) const NOT_BOTH: &str =
    "if test -e totals.txt && test -e taxes.txt; then echo the sums differ; exit 1; fi";

/// What a variable of the listener holds.
const TOKEN: &str = "example-value";

/// A branch from `main` with one commit.
pub(super) fn change(lab: &Lab, branch: &str) {
    git(&lab.api, &["checkout", "-q", "-b", branch, "main"]);
    write(&lab.api, &format!("{branch}.txt"), "new\n");
    git(&lab.api, &["add", "--all"]);
    git(
        &lab.api,
        &["commit", "-q", "-m", &format!("Bring {branch}")],
    );
    git(&lab.api, &["checkout", "-q", "main"]);
}

/// What the machine answers to an ask about its candidates.
pub(super) fn asked(browser: &Browser, want: &Value) -> Value {
    answer(browser, &json!({"want": "candidates", "candidates": want}))["candidates"].take()
}

#[test]
fn a_candidate_checked_in_the_terminal_is_told_in_the_browser_without_what_its_commands_are() {
    let lab = lab(true);
    change(&lab, "totals");
    change(&lab, "taxes");
    let file = format!(
        "[[candidates]]\nname = \"release\"\nbase = \"main\"\nrecipient = \"production\"\n\
         variables = [\"SHOP_TOKEN\", \"CACHE_DIR\"]\n\
         [candidates.changes]\ncommand = \"./tools/approved\"\n\
         [[candidates.prepare]]\nname = \"install\"\ncommand = \"touch .git-ignored\"\n\
         [[candidates.checks]]\nname = \"sums\"\ncommand = \"{NOT_BOTH}\"\n"
    );
    write(&lab.api, ".git/yw/release.toml", &file);
    let check = ["candidate", "check", "release", "--change=totals"];
    let checked = lab.yw(&[&check[..], &["--change=taxes", "--json"]].concat());
    assert_eq!(checked.status.code(), Some(1), "{}", text(&checked.stderr));
    let id = serde_json::from_slice::<Value>(&checked.stdout).unwrap()["candidate"]["id"].take();
    let id = id.as_str().unwrap();

    let kept = kept(&lab, "candidates");
    let lost = kept[0].with_file_name("e".repeat(64));
    fs::create_dir(&lost).unwrap();
    let record = lost.join("candidate.json");
    fs::write(&record, "{}").unwrap();
    fs::set_permissions(&record, Permissions::from_mode(0o600)).unwrap();

    let _listener = Listener::at_a_terminal(&lab, &[], &[("SHOP_TOKEN", TOKEN)]);
    let browser = browser(&lab);
    let look = asked(&browser, &json!({"do": "look"}));
    let here = &look["here"];
    let scenario = &here["scenarios"]["told"]["first"][0];
    assert_eq!(scenario["name"], "release", "{look}");
    assert_eq!(scenario["lacks"]["checks"]["first"], json!(["CACHE_DIR"]));
    assert_eq!(here["kept"][0]["candidate"], id, "{look}");
    assert_eq!(here["kept"][0]["standing"], "broken");
    assert_eq!(here["kept"][1]["candidate"], "e".repeat(64), "{look}");
    let why = "it cannot be read, and yw candidate list says why";
    assert_eq!(here["kept"][1]["why"], why);

    let told = asked(&browser, &json!({"do": "report", "candidate": id}));
    let report = &told["report"];
    let names: Vec<&Value> = report["verdict"]["changes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|place| &report["changes"][place.as_u64().unwrap() as usize]["name"])
        .collect();
    assert_eq!(names, ["totals", "taxes"], "{told}");
    assert_eq!(report["verdict"]["failure"]["step"], "sums");
    assert_eq!(report["printed"][0]["tail"], "the sums differ\n", "{told}");

    let both = format!("{look}{told}");
    for secret in ["test -e", "tools/approved", "touch ", TOKEN] {
        assert!(!both.contains(secret), "{secret}: {both}");
    }
}
