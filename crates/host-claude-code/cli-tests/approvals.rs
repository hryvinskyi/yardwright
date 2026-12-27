//! Runs whose agent answers first: a person reads the answer on the item, and approves it or says what
//! to change.

use super::*;

/// A plan that a person approves before the work on it begins.
const PLANNED: &str = r#"contract = 1
title = "A plan first"
[[steps]]
name = "plan"
does = "answer"
instructions = "Say how you will do the item."
[[steps]]
name = "agreed"
does = "approval"
[[steps]]
name = "build"
does = "work"
instructions = "Do the item as the plan says."
[[steps]]
name = "checks"
does = "checks"
"#;

/// An answer that a person approves, and no work.
const STUDIED: &str = r#"contract = 1
title = "An answer, approved"
[[steps]]
name = "research"
does = "answer"
instructions = "Answer the question of the item."
[[steps]]
name = "agreed"
does = "approval"
"#;

/// The lab with both pipelines, whose agent also answers: one that may only read, and is asked for no
/// verdict, says what the file `answers-<n>` holds on its n-th call, as a JSON string, and beside it to
/// its person what the file `beside-<n>` holds.
pub(super) fn answering() -> Lab {
    let lab = lab(true);
    describe(&lab, "planned", PLANNED);
    describe(&lab, "studied", STUDIED);
    let path = lab.bin.join("claude");
    let mut script = fs::read_to_string(&path).unwrap();
    for (before, lines) in [
        (
            "hang() {",
            "case \" $* \" in *'\"verdict\"'*) ;; *\" --tools \"*) what=answer ;; esac\n",
        ),
        (
            "if [ $what = implement ]; then\n  if",
            r#"if [ $what = answer ]; then
  said=$(cat "$here/answers-$n" 2>/dev/null || echo '"Round each line."')
  beside=$(cat "$here/beside-$n" 2>/dev/null || echo '""')
  printf '{"type":"result","subtype":"success","is_error":false,"session_id":"s-1","total_cost_usd":0.01,"result":"","structured_output":{"summary":%s,"assumptions":[],"questions":[],"reply":%s},"terminal_reason":"completed"}\n' "$said" "$beside"
  exit 0
fi
"#,
        ),
    ] {
        assert!(script.contains(before));
        script = script.replacen(before, &format!("{lines}{before}"), 1);
    }
    fs::write(path, script).unwrap();
    lab
}

/// Has the agent say `text` on its `call`-th answer.
pub(super) fn answers(lab: &Lab, call: u32, text: &str) {
    let said = Value::from(text).to_string();
    fs::write(lab.bin.join(format!("answers-{call}")), said).unwrap();
}

/// Has the agent say `text` to its person alone, beside its `call`-th answer.
pub(super) fn says_beside(lab: &Lab, call: u32, text: &str) {
    let said = Value::from(text).to_string();
    fs::write(lab.bin.join(format!("beside-{call}")), said).unwrap();
}

/// The texts of the notes on the item, oldest first.
pub(super) fn notes(lab: &Lab, item: &str) -> Vec<String> {
    let detail = lab.item_json(item);
    let notes = detail["context"]["notes"].as_array().unwrap();
    let texts = notes.iter().rev();
    texts
        .map(|note| note["text"].as_str().unwrap().to_owned())
        .collect()
}

pub(super) fn holds(lab: &Lab, item: &str) -> usize {
    let detail = lab.item_json(item);
    detail["context"]["holds"].as_array().unwrap().len()
}

pub(super) fn id(lab: &Lab, item: &str) -> String {
    lab.item_json(item)["item"]["id"].to_string()
}

pub(super) fn succeeded(asked: &std::process::Output) -> String {
    assert!(asked.status.success(), "{}", text(&asked.stderr));
    text(&asked.stdout)
}

/// The run as `yw run status` tells a program of it.
pub(super) fn status(lab: &Lab, key: &str) -> Value {
    let told = succeeded(&lab.yw(&["run", "status", "--json"]));
    let told: Value = serde_json::from_str(&told).unwrap();
    let runs = told.as_array().unwrap().iter();
    let mut run = runs.filter(|run| run["run"] == key);
    run.next().unwrap().clone()
}

#[test]
fn an_answer_goes_back_until_a_person_approves_it_and_the_work_goes_on_in_its_session() {
    let lab = answering();
    for (call, says) in [
        (1, "Round the total."),
        (2, "Round each line."),
        (3, "Round each line, half up."),
    ] {
        answers(&lab, call, says);
    }
    let item = lab.item(401, "Round the bill");
    let ran = lab.yw(&["run", &item, "--pipeline", "planned"]);
    let out = succeeded(&ran);
    let key = Lab::key(&ran);
    assert!(
        out.contains(&format!("yw run answer {key} Approve")),
        "{out}"
    );
    let answer = |says: &str| format!("Answer of run {key}, step plan:\n{says}");
    let question = |turn: u32| {
        format!(
            "Run {key} asks:\n1. Approve what step `plan` says? Its answer is a note on this item.\n   \
             a) Approve\n\nAnswer with: yw run answer {key} \"<your answer>\"\n\nQuestion turn {turn}."
        )
    };
    let reply = |says: &str| format!("Answer to run {key}:\n{says}");
    let mut said = vec![answer("Round the total."), question(1)];
    assert_eq!(notes(&lab, &item), said);

    for (turn, changes, next) in [
        (2, "Not the total: each line.", "Round each line."),
        (3, "Approve, but half up.", "Round each line, half up."),
    ] {
        succeeded(&lab.yw(&["run", "answer", &key, changes]));
        said.extend([reply(changes), answer(next), question(turn)]);
        assert_eq!(notes(&lab, &item), said);
        assert_eq!(holds(&lab, &item), 1);
        let prompt = lab.bin.join(format!("answer-prompt-{turn}"));
        let prompt = fs::read_to_string(prompt).unwrap();
        assert!(prompt.contains(changes), "{prompt}");
        // What was said to an earlier question answers this one no more.
        succeeded(&lab.yw(&["run", "watch", &key, "--once"]));
        assert_eq!(lab.calls("answer"), turn);
    }
    assert_eq!(lab.calls("implement"), 0);

    let approved = lab.yw(&["run", "answer", &key, "approve"]);
    published_unreviewed(&lab, &approved);
    let out = text(&approved.stdout);
    assert!(out.contains(" 0 fix rounds"), "{out}");
    let args = fs::read_to_string(lab.bin.join("implement-args-1")).unwrap();
    assert!(args.contains("--resume s-1"), "{args}");
    assert_eq!(
        lab.calls_of("claude"),
        "answer\nanswer\nanswer\nimplement\n"
    );
    assert_eq!(holds(&lab, &item), 0);
}

#[test]
fn an_answer_whose_sending_was_cut_short_is_on_the_item_once_and_before_its_approval_is_asked() {
    let lab = answering();
    let long = "Round each line of the bill.\n".repeat(100);
    let long = long.trim_end();
    for (number, lost, again) in [
        (402, "files", ["run", "resume"].as_slice()),
        (403, "notes", ["run", "watch", "--once"].as_slice()),
    ] {
        let call = lab.calls("answer") + 1;
        answers(&lab, call, long);
        says_beside(&lab, call, "The price list could not be opened.");
        let item = lab.item(number, "Round the bill");
        let route = format!("/v1/items/{}/{lost}", id(&lab, &item));
        lab.server.refuse_response_once("POST", &route);
        let ran = lab.yw(&["run", &item, "--pipeline", "planned"]);
        let told = succeeded(&ran);
        let key = Lab::key(&ran);
        let goes_on = format!("yw run resume {key} puts it there and asks you.");
        assert!(told.contains(&goes_on), "{lost}: {told}");
        for asked in ["Approve", "The price list could not be opened."] {
            assert!(!told.contains(asked), "{lost}: {told}");
        }
        let asks = format!("Run {key} asks:");
        let is_asked = |notes: &[String]| notes.iter().any(|note| note.starts_with(&asks));
        assert!(!is_asked(&notes(&lab, &item)), "{lost}");
        assert_eq!(holds(&lab, &item), 0, "{lost}");

        let told = succeeded(&lab.yw(&[again, &[&key]].concat()));
        let beside = "Its agent answered: The price list could not be opened.\n1. Approve what step \
                      `plan` says? Its answer is a note on this item.\n   a) Approve\nApprove it with";
        assert_eq!(told.matches(beside).count(), 1, "{lost}: {told}");
        let told = succeeded(&lab.yw(&["run", "resume", &key]));
        assert_eq!(told.matches(beside).count(), 1, "{lost}: {told}");
        let [answer, question] = &notes(&lab, &item)[..] else {
            panic!("{lost}: {:?}", notes(&lab, &item));
        };
        assert!(question.starts_with(&asks), "{question}");
        assert_eq!(holds(&lab, &item), 1);
        let begins = format!("Answer of run {key}, step plan:\nRound each line of the bill.\n");
        assert!(answer.starts_with(&begins), "{answer}");
        let listed = succeeded(&lab.yw(&["file", "list", &item, "--json"]));
        let listed: Value = serde_json::from_str(&listed).unwrap();
        let [file] = &listed["files"].as_array().unwrap()[..] else {
            panic!("{lost}: {listed}");
        };
        assert_eq!(file["name"], format!("answer-{key}.md"));
        let on_note = &lab.item_json(&item)["context"]["notes"][1]["files"][0]["id"];
        assert_eq!(&file["id"], on_note, "{listed}");
        let copy = lab.root.path().join(&key);
        let to = copy.to_str().unwrap();
        succeeded(&lab.yw(&["file", "get", &item, &file["id"].to_string(), "--to", to]));
        assert_eq!(fs::read_to_string(copy).unwrap(), long);
    }
}

#[test]
fn consent_to_the_last_answer_ends_a_run_that_has_no_money_and_no_program_left() {
    let lab = answering();
    every_run(&lab, "budget_usd = 0.01");
    let ask = |number: u32| {
        let item = lab.item(number, "Why is the bill a cent off?");
        let ran = lab.yw(&["run", &item, "--pipeline", "studied"]);
        succeeded(&ran);
        (item, Lab::key(&ran))
    };
    let (_, sent_back) = ask(404);
    let words = lab.yw(&["run", "answer", &sent_back, "Look at the discount too."]);
    let out = succeeded(&words);
    assert!(out.contains("budget"), "{out}");
    assert_eq!(status(&lab, &sent_back)["state"], "failed");

    let (item, key) = ask(405);
    let asked = notes(&lab, &item).pop().unwrap();
    // Its author takes the answer off the item, and nothing puts it there again.
    let answer = lab.item_json(&item)["context"]["notes"][1]["id"].to_string();
    succeeded(&lab.yw(&["note", &item, "--delete", &answer]));
    let claims = format!("/v1/items/{}/claim", id(&lab, &item));
    let claimed = lab.server.requests_to(&claims);
    fs::remove_file(lab.bin.join("claude")).unwrap();
    succeeded(&lab.yw(&["run", "answer", &key, "Approve"]));
    assert_eq!(status(&lab, &key)["state"], "answered");
    assert_eq!(lab.server.requests_to(&claims), claimed);
    // The hold of its question is lifted, and one tells its person that it answered.
    assert_eq!(holds(&lab, &item), 1);
    let consent = format!("Answer to run {key}:\nApprove");
    assert_eq!(notes(&lab, &item), [asked, consent]);
}

#[test]
fn an_answer_approved_before_the_server_took_it_is_on_the_item_ahead_of_the_consent() {
    let lab = answering();
    let item = lab.item(406, "Why is the bill a cent off?");
    let route = format!("/v1/items/{}/notes", id(&lab, &item));
    lab.server.refuse_once("POST", &route);
    let ran = lab.yw(&["run", &item, "--pipeline", "studied"]);
    succeeded(&ran);
    let key = Lab::key(&ran);
    assert_eq!(notes(&lab, &item), [""; 0]);
    succeeded(&lab.yw(&["run", "answer", &key, "Approve"]));
    assert_eq!(
        notes(&lab, &item),
        [
            format!("Answer of run {key}, step research:\nRound each line."),
            format!("Answer to run {key}:\nApprove"),
        ]
    );
}

#[test]
fn consent_in_the_browser_ends_a_run_though_a_claim_beside_it_went_stale_meanwhile() {
    let lab = answering();
    let related = lab.item(407, "Round the refund");
    succeeded(&lab.yw(&["claim", &related]));
    let item = lab.item(408, "Why is the bill a cent off?");
    let ran = lab.yw(&["run", &item, "--pipeline", "studied", "--related", &related]);
    succeeded(&ran);
    let key = Lab::key(&ran);
    let form = format!("/ui/questions/{}/{key}/1/answer", id(&lab, &item));
    let browser = lab.server.browser(&lab.alice).unwrap();
    browser.submit(&form, &[("choice-1", "1")]).unwrap();
    lab.server.advance(time::Duration::hours(2));

    succeeded(&lab.yw(&["run", "watch", &key, "--once"]));
    assert_eq!(status(&lab, &key)["reason"], "answered");
}
