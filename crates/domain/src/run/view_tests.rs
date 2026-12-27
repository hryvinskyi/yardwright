//! Which pictures a story names, and what it takes of them from another machine.

use serde_json::{Value, json};

use super::story::Story;
use super::view::{After, Picture, PictureDigest, PngSize, ShownView, ViewName};
use crate::commit::CommitSha;

const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

fn picture(digit: char) -> Picture {
    let size = PngSize {
        width: 1440,
        height: 900,
    };
    let sha256 = PictureDigest::parse(&digit.to_string().repeat(64)).unwrap();
    Picture::new(sha256, size, 640, CommitSha::parse(COMMIT).unwrap()).unwrap()
}

fn view(name: &str, caption: &str, before: Option<char>, after: After) -> ShownView {
    let name = ViewName::parse(name).unwrap();
    ShownView::new(name, caption, before.map(picture), after)
}

fn after(digit: char) -> After {
    After::Picture(picture(digit))
}

fn story() -> Story {
    Story::new("Skip refunds", "They cost a fee.", &[], &[]).unwrap()
}

/// How `digit` travels as a picture.
fn told(digit: char) -> Value {
    json!({
        "sha256": digit.to_string().repeat(64),
        "width": 1440,
        "height": 900,
        "size": 640,
        "commit": COMMIT,
    })
}

#[test]
fn the_sides_of_a_picture_are_read_from_a_png_file_alone() {
    let png = |width: u32, height: u32| {
        let mut file = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        file.extend(width.to_be_bytes());
        file.extend(height.to_be_bytes());
        file
    };
    let read = |content: &[u8]| PngSize::read(content).map(|size| (size.width, size.height));
    assert_eq!(read(&png(1440, 900)), Some((1440, 900)));
    assert_eq!(read(&png(1, 20_000)), Some((1, 20_000)));
    for (width, height) in [(0, 900), (1440, 0), (20_001, 900), (1440, 20_001)] {
        assert_eq!(read(&png(width, height)), None, "{width} by {height}");
    }
    assert_eq!(read(&png(1440, 900)[..23]), None, "the header breaks off");
    let mut other = png(1440, 900);
    other[12] = b'X';
    assert_eq!(read(&other), None, "it begins with another part");
    assert_eq!(read(b"<!doctype html><title>Not found</title>"), None);
}

#[test]
fn a_story_shows_the_first_six_views_and_the_first_of_one_name() {
    let mut views = vec![
        view("cart", "The fee\nis gone", Some('a'), after('b')),
        view("cart", "Once more", None, after('c')),
        view("menu", " \u{200b}", None, After::Missing("no\nfile".into())),
    ];
    views.extend((1..=5).map(|page| view(&format!("page-{page}"), "Page", None, after('d'))));
    let story = story().with_views(views, "Nothing to see.");
    let shown: Vec<_> = story
        .views()
        .iter()
        .map(|view| view.name().as_str())
        .collect();
    assert_eq!(
        shown,
        ["cart", "menu", "page-1", "page-2", "page-3", "page-4"]
    );
    assert_eq!(story.views()[0].caption(), "The fee is gone");
    assert_eq!(
        story.views()[1].caption(),
        "menu",
        "its name stands for a caption"
    );
    assert_eq!(*story.views()[1].after(), After::Missing("no file".into()));
    assert_eq!(story.no_views(), None, "there is something to see");
}

#[test]
fn a_story_names_each_of_its_pictures_once() {
    let views = vec![
        view("cart", "", Some('a'), after('b')),
        view("menu", "", Some('b'), After::Missing("no file".into())),
        view("page", "", None, after('a')),
    ];
    let story = story().with_views(views, "");
    let named: Vec<_> = story.pictures().into_iter().cloned().collect();
    assert_eq!(named, [picture('a'), picture('b')]);
}

#[test]
fn a_story_travels_with_its_views_and_without_a_word_of_them_when_it_has_none() {
    let shown = story().with_views(
        vec![
            view("cart", "The fee is gone", Some('a'), after('b')),
            view(
                "menu",
                "The new entry",
                None,
                After::Missing("no file".into()),
            ),
        ],
        "",
    );
    let without = json!({
        "title": "Skip refunds", "why": "They cost a fee.", "changes": [], "checks": [],
    });
    let with = |field: &str, value: Value| {
        let mut story = without.clone();
        story[field] = value;
        story
    };
    let views = json!([
        {"name": "cart", "caption": "The fee is gone", "before": told('a'), "after": told('b')},
        {"name": "menu", "caption": "The new entry", "missing": "no file"},
    ]);
    let hidden = story().with_views(vec![], "Only a\nlog line.");
    for (story, told) in [
        (shown, with("views", views)),
        (hidden, with("no_views", json!("Only a log line."))),
        (story(), without.clone()),
    ] {
        assert_eq!(serde_json::to_value(&story).unwrap(), told);
        assert_eq!(serde_json::from_value::<Story>(told).unwrap(), story);
    }
}

#[test]
fn a_view_without_a_picture_always_says_something_in_its_place() {
    let said = |view: &ShownView| match view.after() {
        After::Missing(why) => why.clone(),
        After::Picture(_) => String::new(),
    };
    let told: ShownView =
        serde_json::from_value(json!({"name": "cart", "caption": "", "missing": " "})).unwrap();
    let made = view("cart", "", None, After::Missing("\n".to_owned()));
    assert_eq!(said(&made), "There is no picture.");
    assert_eq!(told, made);
}

#[test]
fn views_beyond_their_limits_are_refused_by_the_name_of_the_field() {
    let cart = json!({"name": "cart", "caption": "The fee is gone", "after": told('b')});
    let changed = |field: &str, value: Value| {
        let mut view = cart.clone();
        view[field] = value;
        view
    };
    let pictured = |field: &str, value: Value| {
        let mut picture = told('a');
        picture[field] = value;
        changed("before", picture)
    };
    let refusal = |views: Value, none: Value| {
        let story = json!({
            "title": "", "why": "Why", "changes": [], "checks": [], "views": views, "no_views": none,
        });
        serde_json::from_value::<Story>(story).map_err(|error| error.to_string())
    };
    assert!(refusal(json!([cart]), json!("")).is_ok());
    assert!(refusal(json!([pictured("size", json!(5_242_880))]), json!("")).is_ok());
    let named = |page: usize| {
        let mut view = cart.clone();
        view["name"] = json!(format!("page-{page}"));
        view
    };
    let many: Vec<Value> = (1..=7).map(named).collect();
    for (views, none, field) in [
        (json!(many), json!(""), "`views`"),
        (json!([cart, cart]), json!(""), "`views`"),
        (
            json!([changed("name", json!("Cart"))]),
            json!(""),
            "the name of a view",
        ),
        (
            json!([changed("caption", json!("a".repeat(121)))]),
            json!(""),
            "`caption`",
        ),
        (
            json!([changed("missing", json!("no file"))]),
            json!(""),
            "`after`",
        ),
        (json!([changed("after", Value::Null)]), json!(""), "`after`"),
        (
            json!([{"name": "cart", "caption": "", "missing": "a\nb"}]),
            json!(""),
            "`missing`",
        ),
        (
            json!([pictured("sha256", json!("ab"))]),
            json!(""),
            "SHA-256",
        ),
        (json!([pictured("width", json!(0))]), json!(""), "`width`"),
        (
            json!([pictured("height", json!(20_001))]),
            json!(""),
            "`height`",
        ),
        (json!([pictured("size", json!(0))]), json!(""), "`size`"),
        (
            json!([pictured("size", json!(5_242_881))]),
            json!(""),
            "`size`",
        ),
        (json!([]), json!("a".repeat(201)), "`no_views`"),
    ] {
        let why = refusal(views, none).unwrap_err();
        assert!(why.contains(field), "{field}: {why}");
    }
}
