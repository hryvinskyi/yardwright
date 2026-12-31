//! What a build said of a commit, asked of files that were changed since.

use yw_code_graph::View;
use yw_code_model::answer::{Answer, Exploration};
use yw_code_model::evidence::Confidence;

use crate::builds::{Build, DEFINITION, UTF8, builds_of, document, occurrence};
use crate::support::{Checkout, gaps, label, uses};

const MAIL: &str = "pub struct Mail;
impl Mail { pub fn send(&self) {} }
pub struct Fax;
impl Fax { pub fn send(&self) {} }
";

/// The text says where the first call leads, and only a build knows it of the second one.
const RUN: &str = "use crate::desk::a;
pub fn run() { a().send(); }
pub fn odd() { made!().send(); }
";

fn workspace() -> Checkout {
    Checkout::of(&[
        (
            "Cargo.toml",
            "[workspace]\nmembers = [\"post\", \"spare\"]\n",
        ),
        (
            "post/Cargo.toml",
            "[package]\nname = \"post\"\nversion = \"0.1.0\"\n",
        ),
        ("post/src/lib.rs", "mod desk;\nmod mail;\nmod run;\n"),
        ("post/src/mail.rs", MAIL),
        (
            "post/src/desk.rs",
            "use crate::mail::{Fax, Mail};\npub fn a() -> Mail { Mail }\n",
        ),
        ("post/src/run.rs", RUN),
        (
            "spare/Cargo.toml",
            "[package]\nname = \"spare\"\nversion = \"0.1.0\"\n",
        ),
        ("spare/src/lib.rs", "pub fn spare() -> u8 { 1 }\n"),
    ])
}

/// Who calls a method, how sure that is, and how many builds say so of the commit.
fn callers(answer: &Answer<Exploration>, revision: &str) -> Vec<(String, Confidence, usize)> {
    let links = answer.result.links.iter();
    links
        .filter(|link| label(link.to()).ends_with("send"))
        .map(|link| {
            let builds = builds_of(link);
            assert!(builds.iter().all(|(_, of)| *of == revision), "{builds:?}");
            let from = label(link.from()).trim_start_matches("post/src/run.rs#");
            (from.to_owned(), link.confidence(), builds.len())
        })
        .collect()
}

#[test]
fn the_word_of_a_build_stays_proven_until_what_its_place_depends_on_is_another() {
    let checkout = workspace();
    let revision = checkout.commit();
    let mail = "tool cargo post 0.1.0 mail/Mail#send().";
    let call = |line| {
        let mut call = occurrence(RUN, line, 0, UTF8, mail, 0);
        let text = RUN.lines().nth(call.range[0] as usize).unwrap();
        let start = i32::try_from(text.find("send").unwrap()).unwrap();
        call.range = vec![call.range[0], start, start + 4];
        call
    };
    let build = Build::new(
        &checkout,
        "debug",
        &revision,
        &[
            document(
                "post/src/mail.rs",
                UTF8,
                vec![occurrence(MAIL, "send", 0, UTF8, mail, DEFINITION)],
            ),
            document(
                "post/src/run.rs",
                UTF8,
                vec![call("fn run"), call("fn odd")],
            ),
        ],
    );
    assert_eq!(build.import(&checkout).unwrap().bindings, 2);
    let proven = |name: &str| (name.to_owned(), Confidence::Proven, 1);
    let of_mail = || checkout.explore("Mail::send");
    assert_eq!(
        callers(&of_mail(), &revision),
        [proven("run"), proven("odd")]
    );
    assert_eq!(uses(&checkout.explore("Fax::send")), [""; 0]);

    // Another package, on which this one does not rest.
    checkout.write(
        "spare/src/lib.rs",
        "pub fn spare(more: u8) -> u8 { more }\n",
    );
    assert_eq!(
        callers(&of_mail(), &revision),
        [proven("run"), proven("odd")]
    );

    // A third file that names neither of the two places gives another type.
    checkout.write(
        "post/src/desk.rs",
        "use crate::mail::{Fax, Mail};\npub fn a() -> Fax { Fax }\n",
    );
    for view in [View::Working, View::Staged] {
        if view == View::Staged {
            checkout.git(&["add", "."]);
        }
        let answer = checkout.explore_in(&view, "Mail::send");
        let candidate = ("odd".to_owned(), Confidence::Possible, 1);
        assert_eq!(callers(&answer, &revision), [candidate]);
        let gap = answer.gaps().iter().find(|gap| {
            let site = gap.site.map(|site| site.place.line);
            site == Some(3) && format!("{:?}", gap.reason) == "BaseMoved"
        });
        let gap = gap.unwrap_or_else(|| panic!("{:?}", gaps(&answer)));
        assert!(gap.detail.as_ref().unwrap().contains(&revision), "{gap:?}");
        assert_eq!(
            uses(&checkout.explore_in(&view, "Fax::send")),
            ["post/src/run.rs#run calls post/src/mail.rs#Fax::send"]
        );
    }
}
