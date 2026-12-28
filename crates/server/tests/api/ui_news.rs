//! The News tab of Inbox: what others did to the items a member follows, what of it is unread, and
//! the forms that mark it read.

use axum::http::StatusCode;
use serde_json::json;

use yw_domain::member::Role;

use crate::support::{Person, World};
use crate::ui_support::{Browser, Page, sign_in};

const NEWS: &str = "/ui/inbox?tab=news";
const READ: &str = "/ui/news/read";

/// alice, who made an item and so follows it, signed in, and bob, who writes on it.
struct Desk {
    world: World,
    alice: Person,
    bob: Person,
    item: u64,
    browser: Browser,
}

impl Desk {
    async fn new() -> Self {
        let world = World::new().await;
        let alice = world.project("acme", "alice").await;
        let bob = world.member(&alice, "bob", Role::Member).await;
        let item = world.item(&alice, None, "Refund rounding").await;
        let browser = sign_in(&world, &alice).await;
        Self {
            world,
            alice,
            bob,
            item,
            browser,
        }
    }

    async fn note(&self, who: &Person, text: &str) {
        let notes = format!("/v1/items/{}/notes", self.item);
        let made = self.world.post(who, &notes, json!({"text": text})).await;
        assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
    }

    async fn page(&self, path: &str) -> Page {
        let page = self.browser.get(&self.world, path).await;
        assert_eq!(page.status, StatusCode::OK, "{}", page.text);
        page
    }

    async fn send(&self, token: &str, name: &str, value: &str) -> Page {
        let fields = [("csrf", token), (name, value)];
        self.browser.post(&self.world, READ, &fields).await
    }
}

/// How many times `part` stands in the page.
fn times(page: &Page, part: &str) -> usize {
    page.text.matches(part).count()
}

/// The counters of the tab and of Inbox in the navigation.
fn assert_counted(page: &Page, count: &str) {
    let hot = if count == "0" { "" } else { " k--hot" };
    for counter in [
        format!(r#"News<span class="k">{count}</span></a>"#),
        format!(r#"Inbox<span class="k{hot}">{count}</span>"#),
    ] {
        assert!(page.text.contains(&counter), "{counter} in {}", page.text);
    }
}

/// The value of the first field `name` of the page's forms.
fn field(page: &Page, name: &str) -> String {
    let start = format!(r#"name="{name}" value=""#);
    let (_, rest) = page.text.split_once(&start).unwrap();
    rest.split_once('"').unwrap().0.to_owned()
}

const UNREAD: &str = r#"<span class="s s--review" aria-hidden="true"></span>"#;

#[tokio::test]
async fn news_tells_who_did_what_to_which_item_and_is_marked_read_one_by_one_or_all_that_was_shown()
{
    let desk = Desk::new().await;
    desk.note(&desk.alice, "Half up?").await;
    let page = desk.page(NEWS).await;
    assert_counted(&page, "0");
    assert!(page.text.contains("Nothing here."), "{}", page.text);

    desk.note(&desk.bob, "Half even.").await;
    desk.note(&desk.bob, "As banks do.").await;
    let page = desk.page(NEWS).await;
    assert_counted(&page, "2");
    let row = format!(
        r#"href="/ui/kanban/items/{}">Refund rounding</a>"#,
        desk.item
    );
    assert_eq!(times(&page, &row), 2, "{}", page.text);
    assert_eq!(times(&page, "wrote a note"), 2, "{}", page.text);
    assert_eq!(times(&page, UNREAD), 2, "{}", page.text);
    let none = desk.page("/ui/inbox?tab=news&q=carol").await;
    assert_eq!(times(&none, &row), 0, "{}", none.text);

    let event = field(&page, "events");
    let marked = desk.send(&desk.browser.token, "events", &event).await;
    assert_eq!(marked.status, StatusCode::SEE_OTHER, "{}", marked.text);
    assert_eq!(marked.location(), NEWS);
    let left = desk.page(NEWS).await;
    assert_counted(&left, "1");
    assert_eq!(times(&left, &row), 2, "what is read stays on the list");

    let through = field(&left, "through");
    desk.note(&desk.bob, "Settled.").await;
    let marked = desk.send(&desk.browser.token, "through", &through).await;
    assert_eq!(marked.status, StatusCode::SEE_OTHER, "{}", marked.text);
    assert_counted(&desk.page(NEWS).await, "1");
}

#[tokio::test]
async fn the_button_above_a_narrowed_list_marks_what_it_shows_and_no_more() {
    let desk = Desk::new().await;
    let other = desk.world.item(&desk.alice, None, "Export totals").await;
    desk.note(&desk.bob, "Half even.").await;
    let notes = format!("/v1/items/{other}/notes");
    let made = desk
        .world
        .post(&desk.bob, &notes, json!({"text": "As CSV?"}));
    assert_eq!(made.await.status, StatusCode::CREATED);

    let narrowed = "/ui/inbox?tab=news&q=export";
    let page = desk.page(narrowed).await;
    assert_eq!(times(&page, "Mark these as read"), 1, "{}", page.text);
    let shown = field(&page, "events");
    let marked = desk.send(&desk.browser.token, "events", &shown).await;
    assert_eq!(marked.status, StatusCode::SEE_OTHER, "{}", marked.text);
    let page = desk.page(narrowed).await;
    assert_counted(&page, "1");
    assert_eq!(times(&page, "mark-all"), 0, "{}", page.text);
    let whole = desk.page(NEWS).await;
    assert_eq!(times(&whole, "Mark all as read"), 1, "{}", whole.text);
}

#[tokio::test]
async fn a_form_that_expired_or_names_no_news_marks_nothing() {
    let desk = Desk::new().await;
    desk.note(&desk.bob, "Half even.").await;
    let event = field(&desk.page(NEWS).await, "events");
    let expired = desk.send("another", "events", &event).await;
    assert_eq!(expired.status, StatusCode::FORBIDDEN, "{}", expired.text);
    let too_many = vec![event.as_str(); 101].join(",");
    for (name, value) in [
        ("events", "0"),
        ("events", &format!("{event},")),
        ("events", &too_many),
        ("through", "one"),
        ("q", "bob"),
    ] {
        let refused = desk.send(&desk.browser.token, name, value).await;
        assert_eq!(
            refused.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{name}={value}: {}",
            refused.text
        );
    }
    assert_counted(&desk.page(NEWS).await, "1");
}

#[tokio::test]
async fn above_ninety_nine_the_count_stays_and_a_list_cut_short_says_so_and_marks_its_own_first() {
    let desk = Desk::new().await;
    for number in 0..99 {
        desk.note(&desk.bob, &format!("Note {number}")).await;
    }
    let page = desk.page(NEWS).await;
    assert_counted(&page, "99");
    let older = "Older news is not shown.";
    assert_eq!(times(&page, older), 0, "{}", page.text);

    desk.note(&desk.bob, "One more").await;
    let page = desk.page(NEWS).await;
    assert_counted(&page, "99+");
    assert_eq!(times(&page, older), 0, "{}", page.text);

    desk.note(&desk.bob, "And another").await;
    let page = desk.page(NEWS).await;
    assert_counted(&page, "99+");
    assert_eq!(times(&page, "wrote a note"), 100);
    assert_eq!(times(&page, older), 1, "{}", page.text);

    assert_eq!(times(&page, "Mark these as read"), 1, "{}", page.text);
    let shown = field(&page, "events");
    desk.send(&desk.browser.token, "events", &shown).await;
    let page = desk.page(NEWS).await;
    assert_counted(&page, "1");
    assert_eq!(times(&page, "Mark older news as read"), 1, "{}", page.text);
    let through = field(&page, "through");
    desk.send(&desk.browser.token, "through", &through).await;
    assert_counted(&desk.page(NEWS).await, "0");
}
