use super::*;

const AT: &str = "0123456789abcdef0123456789abcdef01234567";

fn named(text: &str) -> ChangeName {
    ChangeName::parse(text).unwrap()
}

#[test]
fn a_list_may_say_more_than_is_read_of_it() {
    let printed = format!(
        r##"{{"next": null, "changes": [
            {{"id": "#12", "revision": "{AT}", "author": "alice"}},
            {{"id": "#13", "revision": "{AT}", "needs": ["#12"], "item": "gh:acme/widgets#42",
              "title": "Totals\u001b[2J\n of a \u202ecart"}},
            {{"id": "#14", "revision": "{AT}", "title": " "}}
        ]}}"##
    );
    let change = |name, needs, item, title: Option<&str>| ListedChange {
        name: named(name),
        revision: Revision::parse(AT).unwrap(),
        needs,
        item,
        title: title.map(str::to_owned),
    };
    let item = ItemKey::parse("gh:acme/widgets#42").unwrap();
    let listed = listed(printed.as_bytes()).unwrap().whole().unwrap();
    assert_eq!(listed[0], change("#12", Vec::new(), None, None));
    assert_eq!(listed[2], change("#14", Vec::new(), None, None));
    // It goes to a terminal and into notes, so it is one line and holds nothing that a reader does not see.
    let title = listed[1].title.as_deref();
    let shown = title.unwrap();
    assert!(
        !shown.chars().any(|c| c.is_control() || c == '\u{202e}'),
        "{shown:?}"
    );
    assert!(
        shown.starts_with("Totals") && shown.ends_with("cart"),
        "{shown:?}"
    );
    assert_eq!(
        listed[1],
        change("#13", vec![named("#12")], Some(item), title)
    );
}

#[test]
fn a_list_that_names_no_commit_or_item_is_refused_with_the_change() {
    for (row, why) in [
        (
            r##""id": "#12""##.to_owned(),
            "'#12' cannot be read: missing field `revision`",
        ),
        (format!(r#""id": "", "revision": "{AT}""#), "'' is no name"),
        (
            r##""id": "#12", "revision": "main""##.to_owned(),
            "#12 is at 'main'",
        ),
        (
            format!(r##""id": "#12", "revision": "{AT}", "needs": [" #11"]"##),
            "is no name",
        ),
        (
            format!(r##""id": "#12", "revision": "{AT}", "item": "forty-two""##),
            "#12 is for the item 'forty-two'",
        ),
    ] {
        let printed = format!(r#"{{"changes": [{{{row}}}]}}"#);
        let refused = listed(printed.as_bytes()).unwrap().whole();
        let refused = refused.unwrap_err().to_string();
        assert!(refused.contains(why), "{refused}");
    }
}
