use super::*;
use serde_json::json;

#[test]
fn a_saved_budget_blocks_new_work_at_its_limit_and_legacy_limits_still_apply() {
    let mut record = json!({
        "key":"r-1","item":42,"state":"preparing","fixes":0,
        "workplace":null,"checks":null,"review":null,"asked":0,"exchange":null,
        "limits":{"time":Duration::MINUTE,"fix_rounds":0,"budget":40},
        "spent":{"time":Duration::ZERO,"known":0,"unpriced":false}
    });
    let legacy: Run = serde_json::from_value(record.clone()).unwrap();
    let prepared = legacy
        .after(prepared(), Spent::time(Duration::MINUTE))
        .unwrap();
    assert_eq!(
        *prepared.state(),
        State::Failed(Failure::Limit(Limit::Time))
    );
    assert_eq!(legacy.limits().fix_rounds(), 0);
    assert_eq!(legacy.limits().budget_left(legacy.spent()), Some(money(40)));

    record["limits"]["tokens"] = json!(20);
    record["spent"]["known_tokens"] = json!(20);
    let restored: Run = serde_json::from_value(record).unwrap();
    let after_preparation = walk(restored, [super::prepared()]);
    assert!(
        matches!(after_preparation.state(), State::Failed(_)),
        "{:?}",
        after_preparation.state()
    );
}

#[test]
fn an_uncapped_interrupted_turn_keeps_usage_unknown_after_another_turn() {
    let mut run = new_run(limits(Duration::MINUTE, 1, None));
    run.mark_agent_in_flight();
    let mut resumed: Run = serde_json::from_value(serde_json::to_value(run).unwrap()).unwrap();
    assert!(resumed.spent().tokens_unknown());
    assert_eq!(resumed.spent().cost(), None);
    assert_eq!(resumed.limit_before_agent(), None);
    resumed.mark_agent_in_flight();
    resumed.mark_agent_returned();
    resumed.record_stage_spent(Spent::agent(Duration::SECOND, Some(money(3)), Some(4)));
    assert_eq!(resumed.spent().known_tokens(), 4);
    assert!(resumed.spent().tokens_unknown());
    assert_eq!(resumed.spent().cost(), None);
}

#[test]
fn questions_cannot_split_a_line_or_break_an_item_note() {
    for invalid in [
        "which\ranswer",
        "a\nb",
        "a\u{7}b",
        "a\u{2028}b",
        "a\u{2029}b",
    ] {
        assert!(Questions::new(vec![invalid.to_owned()]).is_err());
    }
}

#[test]
fn legacy_waiting_questions_with_line_breaks_survive_resume() {
    let waiting = walk(
        new_run(limits(Duration::HOUR, 0, None)),
        [prepared(), asked()],
    );
    let legacy = serde_json::to_string(&waiting).unwrap().replace(
        "Is a refund of zero charged a fee?",
        r"Fee?\nWhich\tcurrency?",
    );
    let restored: Run = serde_json::from_str(&legacy).unwrap();
    let told = walk(restored, [answered()]);
    let questions = &told.exchange().unwrap().questions;
    assert_eq!(questions.all()[0].text(), "Fee?\nWhich\tcurrency?");
    assert!(
        read_report(r#"{"summary":"","assumptions":[],"questions":["Fee?\nWhich\tcurrency?"]}"#)
            .is_err()
    );
}
