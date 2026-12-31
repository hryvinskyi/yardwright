use std::cell::Cell;

use tree_sitter::{Node, Parser, Tree};
use yw_code_model::gaps::StopReason;
use yw_code_model::reader::Budget;

use super::{Open, Visitor, Walked, Way, walk};

/// A budget of so many questions.
struct Questions(Cell<u32>);

impl Budget for Questions {
    fn stop(&self) -> Option<StopReason> {
        let left = self.0.get();
        self.0.set(left.saturating_sub(1));
        (left == 0).then_some(StopReason::Time)
    }
}

fn parsed(text: &str) -> Tree {
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_rust::LANGUAGE.into())
        .unwrap();
    parser.parse(text, None).unwrap()
}

/// Adds the numbers of a text up from the leaves, and takes `other` in place of a macro call.
struct Sum<'t> {
    text: &'t str,
    other: Option<Node<'t>>,
    other_text: &'t str,
    in_other: bool,
    order: Vec<String>,
}

impl<'t> Visitor<'t> for Sum<'t> {
    type Gives = u32;

    fn enter(
        &mut self,
        node: Node<'t>,
        _field: Option<&'t str>,
        _above: Option<&Open<'t, u32>>,
    ) -> Way<'t> {
        if node.is_named() {
            self.order.push(node.kind().to_owned());
        }
        match (node.kind(), self.other) {
            ("macro_invocation", Some(other)) => {
                self.in_other = true;
                Way::Through(other)
            }
            ("string_literal", _) => Way::Past,
            ("line_comment", _) => Way::End,
            _ => Way::Into,
        }
    }

    fn leave(&mut self, left: Open<'t, u32>, _above: Option<&Open<'t, u32>>) -> Option<u32> {
        let text = if self.in_other {
            self.other_text
        } else {
            self.text
        };
        match left.node.kind() {
            "integer_literal" => text[left.node.byte_range()].parse().ok(),
            "macro_invocation" => {
                self.in_other = false;
                Some(left.parts.iter().map(|part| part.gives).sum())
            }
            _ => Some(left.parts.iter().map(|part| part.gives).sum()),
        }
    }
}

fn sum(text: &str, other: &str) -> (Vec<String>, u32, Walked) {
    let (tree, others) = (parsed(text), parsed(other));
    let mut visitor = Sum {
        text,
        other: Some(others.root_node()),
        other_text: other,
        in_other: false,
        order: Vec::new(),
    };
    /// Keeps what the root gave.
    struct Kept<'a, 't>(&'a mut Sum<'t>, u32);
    impl<'t> Visitor<'t> for Kept<'_, 't> {
        type Gives = u32;
        fn enter(
            &mut self,
            node: Node<'t>,
            field: Option<&'t str>,
            above: Option<&Open<'t, u32>>,
        ) -> Way<'t> {
            self.0.enter(node, field, above)
        }
        fn leave(&mut self, left: Open<'t, u32>, above: Option<&Open<'t, u32>>) -> Option<u32> {
            let gives = self.0.leave(left, above);
            if above.is_none() {
                self.1 = gives.unwrap_or_default();
            }
            gives
        }
    }
    let mut kept = Kept(&mut visitor, 0);
    let walked = walk(tree.root_node(), &mut kept, &Questions(Cell::new(u32::MAX)));
    let total = kept.1;
    (visitor.order, total, walked)
}

#[test]
fn each_node_gives_what_its_children_gave_it_and_nodes_can_be_passed_or_replaced() {
    let (order, total, walked) = sum("static A: u8 = 1 + m!(100) + 2;", "const B: u8 = 40;");
    assert_eq!((total, walked), (43, Walked::Whole));
    let numbers = order.iter().filter(|kind| *kind == "integer_literal");
    assert_eq!(numbers.count(), 3);

    let (order, _, _) = sum("static A: &str = \"a\"; static B: u8 = 1;", "");
    let seen = |kind: &str| order.iter().any(|own| own == kind);
    assert!(!seen("string_content") && seen("integer_literal"));

    let (order, _, walked) = sum("static A: u8 = 1; // end\nstatic B: u8 = 2;", "");
    assert_eq!(walked, Walked::Ended);
    assert_eq!(
        order.iter().filter(|kind| *kind == "static_item").count(),
        1
    );
}

#[test]
fn a_tree_nested_a_hundred_thousand_deep_is_gone_through() {
    let depth = 100_000;
    let text = format!(
        "static A: u8 = {}7{};",
        "(".repeat(depth),
        ")".repeat(depth)
    );
    let (order, total, walked) = sum(&text, "");
    assert_eq!((total, walked), (7, Walked::Whole));
    assert!(order.len() > depth);
}

#[test]
fn a_walk_ends_when_its_budget_does() {
    let text = "static A: u8 = 1;".repeat(5000);
    let tree = parsed(&text);
    let mut visitor = Sum {
        text: &text,
        other: None,
        other_text: "",
        in_other: false,
        order: Vec::new(),
    };
    let walked = walk(tree.root_node(), &mut visitor, &Questions(Cell::new(2)));
    assert_eq!(walked, Walked::Stopped);
}
