//! Which changes of the code a proof sees.

use yw_code_model::digest::Digest;

use super::support::{Code, address, facts_of, path};
use crate::{Found, Level, ReadFile};

const RUST: &str = "\
pub struct Gate { limit: u32 }

impl Gate {
    pub fn is_open(&self, count: u32) -> bool {
        count < self.limit && self.name() == \"main gate\"
    }

    fn name(&self) -> &str { \"main gate\" }
}

pub trait Guard {
    fn let_in(&self, count: u32) -> bool;
}
";

const PHP: &str = "<?php
namespace App;

class Gate
{
    private int $limit = 3;

    public function isOpen(int $count): bool
    {
        return $count < $this->limit && $this->name() === 'main gate';
    }

    private function name(): string { return 'main gate'; }
}

interface Guard
{
    public function letIn(int $count): bool;
}
";

/// A level, an edit, and whether it is seen.
type Row = (Level, &'static str, &'static str, bool);

fn check(at: &str, text: &str, of: &str, rows: &[Row]) {
    let of = address(of);
    let before = Code::of(&[(at, text)]);
    for (level, old, new, is_seen) in rows {
        assert_eq!(text.matches(old).count(), 1, "{old:?} stands once in {at}");
        let after = Code::of(&[(at, &text.replace(old, new))]);
        let (before, after) = (
            before.digest(&of, Some(*level)),
            after.digest(&of, Some(*level)),
        );
        assert_eq!(
            before != after,
            *is_seen,
            "{at}, {level:?}: {old:?} to {new:?}"
        );
    }
}

#[test]
fn a_method_is_another_one_for_what_it_says_and_not_for_how_it_is_written() {
    use Level::{Definition, Exists, Signature};
    check(
        "src/gate.rs",
        RUST,
        "Gate::is_open",
        &[
            (Definition, "        count <", "  count\n   <", false),
            (
                Definition,
                "        count <",
                "// Not one more.\ncount <",
                false,
            ),
            (
                Definition,
                "&str { \"main gate\" }",
                "&str { \"side gate\" }",
                false,
            ),
            (Definition, "count <", "count <=", true),
            (Definition, "self.name() ==", "self.title() ==", true),
            (Definition, "== \"main gate\"", "== \"main  gate\"", true),
            (
                Definition,
                "count: u32) -> bool {",
                "count: u64) -> bool {",
                true,
            ),
            (Signature, "count <", "count <=", false),
            (
                Signature,
                "count: u32) -> bool {",
                "count: u64) -> bool {",
                true,
            ),
            (
                Exists,
                "count: u32) -> bool {",
                "count: u64) -> bool {",
                false,
            ),
        ],
    );
    check(
        "src/Gate.php",
        PHP,
        "Gate::isOpen",
        &[
            (Definition, "return $count <", "return $count\n  <", false),
            (
                Definition,
                "return $count <",
                "// Not one more.\nreturn $count <",
                false,
            ),
            (
                Definition,
                "return 'main gate'",
                "return 'side gate'",
                false,
            ),
            (Definition, "$count <", "$count <=", true),
            (Definition, "->name() ===", "->title() ===", true),
            (Definition, "=== 'main gate'", "=== 'main  gate'", true),
            (Definition, "isOpen(int", "isOpen(float", true),
            (Signature, "$count <", "$count <=", false),
            (Signature, "isOpen(int", "isOpen(float", true),
        ],
    );
}

#[test]
fn a_type_is_another_one_for_each_member_and_not_for_the_body_of_one() {
    use Level::Signature;
    check(
        "src/gate.rs",
        RUST,
        "Gate",
        &[
            (Signature, "count <", "count <=", false),
            (Signature, "fn name(&self)", "fn title(&self)", true),
            (Signature, "limit: u32 }", "limit: u32, width: u32 }", true),
            (
                Signature,
                "count: u32) -> bool;",
                "count: u64) -> bool;",
                false,
            ),
        ],
    );
    check(
        "src/gate.rs",
        RUST,
        "Guard",
        &[(
            Signature,
            "-> bool;",
            "-> bool;\n    fn close(&self);",
            true,
        )],
    );
    check(
        "src/Gate.php",
        PHP,
        "Gate",
        &[
            (Signature, "$count <", "$count <=", false),
            (Signature, "function name()", "function title()", true),
        ],
    );
    check(
        "src/Gate.php",
        PHP,
        "Guard",
        &[(
            Signature,
            "letIn(int $count): bool;",
            "letIn(int $count): bool;\n    public function close(): void;",
            true,
        )],
    );
}

#[test]
fn a_method_without_a_body_is_proven_by_what_it_promises() {
    let of = |text: &str| Code::of(&[("src/gate.rs", text)]);
    let guard = address("Guard::let_in");
    let other = RUST.replace("count: u32) -> bool;", "count: u64) -> bool;");
    let [before, after] = [RUST, &other].map(|text| of(text).digest(&guard, None));
    assert_ne!(before, after);
}

#[test]
fn a_file_read_by_itself_gives_the_proof_that_the_graph_gives() {
    for (at, text, of) in [
        ("src/gate.rs", RUST, "Gate::is_open"),
        ("src/gate.rs", RUST, "Gate"),
        ("src/Gate.php", PHP, "Gate::isOpen"),
    ] {
        let located = Code::of(&[(at, text)]).located(&address(of), None);
        let (facts, path) = (facts_of(at, text), path(at));
        let file = ReadFile {
            path: &path,
            content: Digest::of(text.as_bytes()),
            facts: &facts,
            text: Some(text),
        };
        let level = located.proof.as_ref().unwrap().level;
        let again = file.again(located.place.symbol.as_deref().unwrap(), level);
        assert_eq!(again, Found::Here(located));
    }
}
