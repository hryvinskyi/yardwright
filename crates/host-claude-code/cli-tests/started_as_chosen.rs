//! What the person who starts a run chooses for that run alone: the name of its branch, and whether its
//! pull request is a draft.

use super::super::pipelines::answered::researching;
use super::*;

#[test]
fn a_run_works_on_the_branch_its_person_named_and_begins_on_no_other_once_that_is_taken() {
    let lab = lab(true);
    let (reference, _) = new_item(&lab, 271);
    let ran = lab.yw(&["run", &reference, "--branch", "alice/rates"]);
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    let fix = git(&lab.remote(), &["show", "alice/rates:refund.rs"]);
    assert!(fix.contains("skip_zero"), "{fix}");
    let opened_for = fs::read_dir(lab.bin.join("prs")).unwrap().flatten();
    let opened_for: Vec<_> = opened_for.map(|entry| entry.file_name()).collect();
    assert_eq!(opened_for, ["alice_rates"]);
    let claim = lab.item_json(&reference)["claim"].clone();
    assert_eq!(claim["branches"]["api"], "alice/rates", "{claim}");

    let (other, _) = new_item(&lab, 272);
    let ran = lab.yw(&["run", &other, "--branch", "alice/rates"]);
    let said = text(&ran.stdout);
    assert!(said.contains("Rename or remove that one"), "{said}");
    assert_eq!(lab.item_json(&other)["claim"], Value::Null);
    assert_eq!(lab.calls("implement"), 1);
}

#[test]
fn a_protected_name_is_refused_before_the_run_has_a_branch_or_a_tree_unless_nothing_is_to_be_pushed()
 {
    let lab = researching();
    let mut settings = two_repositories();
    settings["repos"][0]["protected_refs"] =
        json!([{"ref": "refs/heads/release/*", "pushers": ["bob"]}]);
    lab.server.settings(&lab.alice, settings).unwrap();
    let made = lab.bin.join("made");
    let notes = format!(
        "case \" $* \" in *' worktree add '*) echo \"$*\" >> '{}' ;; esac\n",
        made.display()
    );
    before_git(&lab, &notes);
    let (free, _) = new_item(&lab, 273);
    lab.yw(&["run", &free, "--branch", "alice/rates"]);
    let trees = fs::read_to_string(&made).unwrap();
    assert!(trees.contains("alice/rates"), "{trees}");

    // The push is judged by the address the project knows the repository by.
    git(&lab.api, &["config", "--unset", &lab.push_rewrite()]);
    let (reference, _) = new_item(&lab, 276);
    let ran = lab.yw(&["run", &reference, "--branch", "release/rates"]);
    let said = text(&ran.stdout);
    assert!(said.contains("release/rates"), "{said}");
    assert!(said.contains("its branch cannot be pushed"), "{said}");
    assert_eq!(fs::read_to_string(&made).unwrap(), trees);
    assert_eq!(lab.item_json(&reference)["claim"], Value::Null);

    let answers = ["--pipeline", "research", "--branch", "release/rates"];
    let ran = lab.yw(&[&["run", &reference][..], &answers].concat());
    let said = text(&ran.stdout);
    assert!(said.contains("answered in a note on its item"), "{said}");
}

#[test]
fn a_draft_chosen_for_one_run_changes_neither_the_settings_nor_the_next_run() {
    let lab = lab(true);
    append(&lab, "[run.pull_request]\ndraft = false\n");
    let settings = || fs::read_to_string(lab.api.join(".git/yw/run.toml")).unwrap();
    let before = settings();
    // The lab writes the value of the draft field down, or that there was none.
    for (number, chosen, opened) in [(274, Some("--draft"), "true"), (275, None, "ready")] {
        let (reference, _) = new_item(&lab, number);
        let ran = lab.yw(&[&["run", &reference][..], chosen.as_slice()].concat());
        assert!(ran.status.success(), "{}", text(&ran.stderr));
        let last = fs::read_to_string(lab.bin.join("opened")).unwrap();
        assert_eq!(last, format!("main {opened}"));
        assert_eq!(settings(), before);
    }
}
