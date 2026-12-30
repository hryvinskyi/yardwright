use super::Condition;

#[test]
fn a_condition_is_the_same_however_it_is_spaced() {
    let same = Condition::of("all(unix,feature=\"a  b\")");
    for text in [
        "all( unix, feature = \"a  b\" )",
        "all(\n    unix,\n    feature = \"a  b\"\n)",
    ] {
        assert_eq!(Condition::of(text), same, "{text}");
    }
    assert_ne!(Condition::of("all(unix,feature=\"a b\")"), same);
    assert_eq!(Condition::of("a  and\tb").as_str(), "a and b");
    assert_eq!(
        Condition::of(r#"x == "a\" b"  "#).as_str(),
        r#"x=="a\" b""#,
        "a quote that is escaped does not end the literal"
    );
}
