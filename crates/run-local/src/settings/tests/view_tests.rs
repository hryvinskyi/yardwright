use super::*;

const CART: &str = "[[run.views]]\nname = \"cart\"\ncommand = \"shoot /cart\"\n";

#[test]
fn a_view_is_not_needed_and_has_five_minutes_unless_it_says_otherwise() {
    let bill = "[[run.views]]\nname = \"bill\"\ncommand = \"shoot /bill\"\nneeded = true\n\
                timeout = \"90s\"\n";
    let settings = parsed(&format!("{CHECK}{CART}{bill}")).unwrap();
    let view = |name: &str, command: &str, needed, timeout| ViewCommand {
        name: ViewName::parse(name).unwrap(),
        command: command.to_owned(),
        needed,
        timeout,
    };
    assert_eq!(
        settings.views,
        [
            view("cart", "shoot /cart", false, Duration::minutes(5)),
            view("bill", "shoot /bill", true, Duration::seconds(90)),
        ]
    );
}

#[test]
fn views_no_run_could_take_are_refused_by_their_key_and_the_rule() {
    let many = |views: usize| -> String {
        (0..views)
            .map(|number| CART.replace("cart", &format!("cart-{number}")))
            .collect()
    };
    assert_eq!(
        parsed(&format!("{CHECK}{}", many(12))).unwrap().views.len(),
        12
    );
    for (views, rule) in [
        (many(13), "12 views at most"),
        (CART.replace("\"cart\"", "\"Cart page\""), "'Cart page'"),
        (format!("{CART}{CART}"), "two views are named 'cart'"),
        (
            CART.replace("shoot /cart", " "),
            "the view 'cart' has no command",
        ),
        (
            format!("{CART}timeout = \"soon\"\n"),
            "above zero like '5m'",
        ),
        (format!("{CART}timeout = \"0s\"\n"), "above zero like '5m'"),
    ] {
        let refused = parsed(&format!("{CHECK}{views}")).unwrap_err().to_string();
        assert!(
            refused.starts_with("run.views: ") && refused.contains(rule),
            "{refused}"
        );
    }
}

#[test]
fn settings_are_read_back_as_they_were_written_and_say_nothing_of_views_they_lack() {
    for (text, has_views) in [
        (CHECK.to_owned(), false),
        (format!("{CHECK}{CART}timeout = \"90s\"\n"), true),
    ] {
        let settings = parsed(&text).unwrap();
        let written = serde_json::to_value(&settings).unwrap();
        assert_eq!(written.get("views").is_some(), has_views, "{written}");
        let read: RunSettings = serde_json::from_value(written).unwrap();
        assert_eq!(read, settings);
    }
}
