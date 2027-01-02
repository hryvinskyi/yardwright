//! That an answer rests on everything that can make it another one.

use yw_code_model::names::RelativePath;
use yw_code_model::touched::Side;

use super::support::{Code, address, facts_of, path, words};
use crate::woken;

const SENDER: (&str, &str) = (
    "mail/Sender.php",
    "<?php class Sender extends Base { function send() {} }",
);
const BASE: (&str, &str) = ("mail/Base.php", "<?php class Base { function stop() {} }");
const OTHER: (&str, &str) = ("mail/Other.php", "<?php class Other { function stop() {} }");

/// Puts a file in the place of the one at its path, and checks that the answer is another one and that the
/// change wakes it.
fn wakes(written: &str, files: &[(&str, &str)], at: &str, text: Option<&str>) {
    let before = Code::of(files);
    let mut after: Vec<_> = files.iter().copied().filter(|file| file.0 != at).collect();
    after.extend(text.map(|text| (at, text)));
    let after = Code::of(&after);
    let asked = address(written);
    let (old, new) = (before.look_up(&asked, None), after.look_up(&asked, None));
    assert_ne!(
        (words(&old.found), &old.found),
        (words(&new.found), &new.found),
        "{written}"
    );
    let facts = |text: &str| facts_of(at, text);
    let old_text = files.iter().find(|file| file.0 == at).map(|file| file.1);
    let (old_facts, new_facts) = (old_text.map(facts), text.map(facts));
    let side = |facts| Side {
        facts,
        conditions: &[],
    };
    let at: RelativePath = path(at);
    let change = woken(
        &at,
        old_facts.as_ref().map(side).as_ref(),
        new_facts.as_ref().map(side).as_ref(),
    );
    assert!(
        !change.is_disjoint(&old.grounds),
        "{written} sleeps through a change of {at}: {:?}",
        old.grounds
    );
}

#[test]
fn each_change_that_makes_an_answer_another_one_touches_what_it_rests_on() {
    let all = [SENDER, BASE, OTHER];
    // A second file with the same end, one that was missing, and one that goes.
    wakes("Base.php", &all, "order/Base.php", Some("<?php"));
    wakes("mail/Gone.php", &all, "mail/Gone.php", Some("<?php"));
    wakes("mail/Base.php", &all, "mail/Base.php", None);
    wakes("order/new", &all, "shop/order/new/a.php", Some("<?php"));
    wakes("gone/a.php", &all, "gone/b.php", Some("<?php"));
    wakes("mail/base.php", &all, "mail/base.php", Some("<?php"));
    // Another base, a method that comes between, and one that goes above.
    let other = SENDER.1.replace("Base", "Other");
    wakes("Sender::stop", &all, SENDER.0, Some(&other));
    let own = SENDER.1.replace("send()", "stop()");
    wakes("Sender::stop", &all, SENDER.0, Some(&own));
    wakes("Sender::stop", &all, BASE.0, Some("<?php class Base {}"));
    wakes("Sender::stop", &[SENDER, OTHER], BASE.0, Some(BASE.1));
    // A call of what a library has.
    let calls = "<?php function ask($one) { $one->fetch(); }";
    wakes("Sender::fetch", &all, "order/ask.php", Some(calls));
    // A second type of the name, and a first one.
    wakes("Other", &all, "order/Other.php", Some(OTHER.1));
    wakes(
        "Later",
        &all,
        "order/Later.php",
        Some("<?php class Later {}"),
    );
}
