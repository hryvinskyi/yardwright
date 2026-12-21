use super::*;

#[test]
fn an_answer_can_resume_only_with_known_tokens_left() {
    let start = || {
        walk(
            new_run(
                limits(Duration::HOUR, 1, None)
                    .with_tokens(Some(10))
                    .unwrap(),
            ),
            [prepared()],
        )
    };
    for (tokens, state) in [
        (Some(9), State::Implementing(Assignment::Answers)),
        (Some(10), State::Failed(Failure::Limit(Limit::Tokens))),
        (None, State::Failed(Failure::Limit(Limit::UnknownTokens))),
    ] {
        let asked = start()
            .after(asked(), Spent::agent(Duration::MINUTE, None, tokens))
            .unwrap();
        let serialized = serde_json::to_string(&asked).unwrap();
        let restored: Run = serde_json::from_str(&serialized).unwrap();
        let answered = walk(restored, [answered()]);
        assert_eq!(*answered.state(), state, "{tokens:?}");
        assert_eq!(answered.spent().worked(), Duration::MINUTE);
        assert_eq!(answered.spent().cost(), None);
    }
}

#[test]
fn review_usage_survives_resume_and_leaves_approved_work_publishable() {
    let run = new_run(
        limits(Duration::HOUR, 1, None)
            .with_tokens(Some(10))
            .unwrap(),
    );
    let work = walk(run, [prepared()])
        .after(
            Step::Implemented,
            Spent::agent(NOTHING, Some(money(3)), Some(4)),
        )
        .unwrap();
    let serialized = serde_json::to_string(&work).unwrap();
    let resumed: Run = serde_json::from_str(&serialized).unwrap();
    let reviewing = walk(resumed, [checked(&[true])]);
    let approved = reviewing
        .after(approved(), Spent::agent(NOTHING, None, Some(6)))
        .unwrap();
    assert_eq!(approved.spent().known_tokens(), 10);
    assert!(!approved.spent().tokens_unknown());
    assert_eq!(approved.spent().cost(), None);
    assert_eq!(approved.limit_before_work(), None);
    assert_eq!(
        *walk(approved, [Step::Published(pr())]).state(),
        State::WaitingForPerson(pr())
    );
}
