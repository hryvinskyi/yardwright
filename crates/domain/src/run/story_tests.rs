//! What a story keeps of the words it is made of, and what it takes from another machine.

use serde_json::{Value, json};

use super::story::{PublishedStory, Story, cut_at_word};
use crate::review::PrRef;

fn owned(texts: &[&str]) -> Vec<String> {
    texts.iter().map(|text| (*text).to_owned()).collect()
}

fn read(told: &Value) -> Result<Story, String> {
    serde_json::from_value(told.clone()).map_err(|error| error.to_string())
}

/// The field, how many characters it takes, and a story that holds `text` there.
type Holding = (&'static str, usize, fn(String) -> Story);

const FIELDS: [Holding; 4] = [
    ("title", 200, |text| {
        Story::new(&text, "Why", &[], &[]).unwrap()
    }),
    ("why", 400, |text| Story::new("", &text, &[], &[]).unwrap()),
    ("changes", 200, |text| {
        Story::new("", "", &[text], &[]).unwrap()
    }),
    ("checks", 100, |text| {
        Story::new("", "Why", &[], &[text]).unwrap()
    }),
];

/// What `story` holds in `field`, whether that is one text or a list of one.
fn held(story: &Story, field: &str) -> String {
    let told = serde_json::to_value(story).unwrap();
    let held = &told[field];
    held.as_str()
        .or_else(|| held[0].as_str())
        .unwrap()
        .to_owned()
}

#[test]
fn a_line_is_cut_between_two_words_and_a_word_that_is_too_long_between_two_characters() {
    for (line, most, cut) in [
        ("one two three", 7, "one two"),
        ("one two three", 6, "one"),
        ("éééé", 3, "ééé"),
        ("yw éééééé", 5, "yw éé"),
        ("yw éééééé", 3, "yw"),
        ("yw éééé", 4, "yw"),
    ] {
        assert_eq!(cut_at_word(line, most), cut, "{line:?} at {most}");
    }
}

#[test]
fn a_story_told_at_length_keeps_the_beginning_of_the_why_and_the_first_five_changes() {
    let why = "refund ".repeat(129);
    assert!(why.len() > 900);
    let changes = owned(&["one", " \n", "two", "three", "four", "five", "six", "seven"]);
    let story = Story::new("Skip\nrefunds  of zero", &why, &changes, &[]).unwrap();
    assert_eq!(story.title(), "Skip refunds of zero");
    let kept = format!("{}refund…", "refund ".repeat(56));
    assert_eq!(story.why(), Some(kept.as_str()));
    assert_eq!(story.changes(), ["one", "two", "three", "four", "five"]);
}

#[test]
fn a_text_as_long_as_its_field_takes_is_kept_whole_and_a_longer_one_ends_with_a_mark() {
    for (field, most, holding) in FIELDS {
        let longest = "é".repeat(most);
        let whole = holding(longest.clone());
        assert_eq!(held(&whole, field), longest, "{field}");
        let cut = holding("é".repeat(most + 1));
        assert_eq!(held(&cut, field), format!("{}…", "é".repeat(most - 1)));
        for story in [whole, cut] {
            let told = serde_json::to_value(&story).unwrap();
            assert_eq!(read(&told), Ok(story), "{field}");
        }
    }
}

#[test]
fn of_many_checks_six_are_named_and_the_rest_counted() {
    let long = "word ".repeat(100);
    let checks = owned(&[
        "unit\ntests",
        long.as_str(),
        "",
        "lint",
        "types",
        "docs",
        "links",
        "build",
        "audit",
    ]);
    let story = Story::new("", "Refunds of zero cost a fee.", &[], &checks).unwrap();
    let cut = format!("{}word…", "word ".repeat(19));
    assert_eq!(
        story.checks(),
        ["unit tests", cut.as_str(), "lint", "types", "docs", "links"]
    );
    assert_eq!(story.more_checks(), 2);
    let told = serde_json::to_value(&story).unwrap();
    assert_eq!(read(&told), Ok(story));
}

#[test]
fn there_is_no_story_without_a_why_or_a_change() {
    let tells = |why: &str, changes: &[&str]| {
        Story::new("Skip refunds", why, &owned(changes), &owned(&["tests"])).is_some()
    };
    assert!(!tells(" \n", &[" "]));
    assert!(!tells("\u{200b}", &["\u{202e} \u{feff}"]));
    assert!(tells("Refunds of zero cost a fee.", &[]));
    assert!(tells("", &["Refunds of zero are free."]));
}

#[test]
fn a_character_that_no_reader_sees_is_left_out_and_one_that_breaks_a_line_parts_two_words() {
    let changes = owned(&["\u{200b}", "Bills\u{2028}add\u{85}up."]);
    let checks = owned(&["\u{feff}", "li\u{ad}nt"]);
    let story = Story::new("\u{202e}Round", "A c\u{2066}ent", &changes, &checks).unwrap();
    assert_eq!(story.title(), "Round");
    assert_eq!(story.why(), Some("A cent"));
    assert_eq!(story.changes(), ["Bills add up."]);
    assert_eq!(story.checks(), ["lint"]);
}

#[test]
fn a_story_travels_with_what_it_says_and_no_field_for_what_it_does_not() {
    let changes = owned(&["Refunds of zero are free."]);
    let checks = owned(&["1", "2", "3", "4", "5", "6", "7"]);
    let all = Story::new("Skip refunds", "They cost a fee.", &changes, &checks).unwrap();
    let little = Story::new("Skip refunds", "", &changes, &[]).unwrap();
    for (story, told) in [
        (
            all,
            json!({
                "title": "Skip refunds",
                "why": "They cost a fee.",
                "changes": ["Refunds of zero are free."],
                "checks": ["1", "2", "3", "4", "5", "6"],
                "more_checks": 1,
            }),
        ),
        (
            little,
            json!({
                "title": "Skip refunds",
                "changes": ["Refunds of zero are free."],
                "checks": [],
            }),
        ),
    ] {
        assert_eq!(serde_json::to_value(&story).unwrap(), told);
        assert_eq!(read(&told), Ok(story));
    }
}

#[test]
fn a_story_beyond_its_limits_is_refused_by_the_name_of_the_field_and_its_limit() {
    let story = json!({"title": "Skip refunds", "why": "They cost.", "changes": [], "checks": []});
    assert!(read(&story).is_ok());
    let refusal = |changed: &[(&str, Value)]| {
        let mut told = story.clone();
        for (field, value) in changed {
            told[*field] = value.clone();
        }
        read(&told).unwrap_err()
    };
    for (field, most, _) in FIELDS {
        let long = "a".repeat(most + 1);
        let value = if story[field].is_array() {
            json!([long])
        } else {
            json!(long)
        };
        let why = refusal(&[(field, value)]);
        assert!(why.contains(field), "{field}: {why}");
        assert!(why.contains(&most.to_string()), "{field}: {why}");
    }
    for (field, value, limit) in [
        ("why", json!("one\ntwo"), "one line"),
        ("changes", json!(["one\u{2028}two"]), "one line"),
        ("title", json!("one\u{202e}two"), "hidden"),
        ("changes", json!(["1", "2", "3", "4", "5", "6"]), "5"),
        ("checks", json!(["1", "2", "3", "4", "5", "6", "7"]), "6"),
    ] {
        let why = refusal(&[(field, value)]);
        assert!(why.contains(field) && why.contains(limit), "{why}");
    }
    let silent = refusal(&[("why", json!(" ")), ("changes", json!([" "]))]);
    assert!(
        silent.contains("why") && silent.contains("changes"),
        "{silent}"
    );
    let no_story = read(&json!("Skip refunds")).unwrap_err();
    assert!(no_story.contains("a story"), "{no_story}");
}

#[test]
fn a_published_story_is_told_in_one_piece_with_its_pull_request() {
    let published = PublishedStory {
        story: Story::new("Skip refunds", "They cost a fee.", &[], &[]).unwrap(),
        pull: PrRef::parse("acme/widgets#7").unwrap(),
        shared: true,
    };
    let mut told = json!({
        "title": "Skip refunds",
        "why": "They cost a fee.",
        "changes": [],
        "checks": [],
        "pull": "acme/widgets#7",
        "shared": true,
    });
    assert_eq!(serde_json::to_value(&published).unwrap(), told);
    let read = |told: &Value| serde_json::from_value::<PublishedStory>(told.clone());
    assert_eq!(read(&told).unwrap(), published);

    told.as_object_mut().unwrap().remove("shared");
    assert!(!read(&told).unwrap().shared, "nobody said it is for all");
    told["why"] = json!("a".repeat(401));
    let refused = read(&told).unwrap_err().to_string();
    assert!(refused.contains("why"), "{refused}");
}
