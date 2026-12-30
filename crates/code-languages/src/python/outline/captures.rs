//! The names that the patterns of a `match` take a value in.

use tree_sitter::Node;

use super::super::written::parts;
use super::Reading;
use super::names::Given;

impl<'t> Reading<'_, 't> {
    /// The names that a pattern of a `case` takes the value in.
    pub(super) fn captures(&mut self, pattern: Node<'t>) {
        let mut waiting = vec![(pattern, false)];
        while let Some((node, is_head)) = waiting.pop() {
            match node.kind() {
                "dotted_name" => {
                    if let [name] = parts(node).as_slice()
                        && !is_head
                    {
                        self.capture(*name, pattern);
                    }
                }
                "identifier" => {}
                "as_pattern" | "splat_pattern" => {
                    for child in parts(node) {
                        if child.kind() == "identifier" {
                            self.capture(child, pattern);
                        } else {
                            waiting.push((child, false));
                        }
                    }
                }
                _ => {
                    let is_class = node.kind() == "class_pattern";
                    for (position, child) in parts(node).into_iter().enumerate() {
                        waiting.push((child, is_class && position == 0));
                    }
                }
            }
        }
    }

    fn capture(&mut self, node: Node<'t>, pattern: Node<'t>) {
        let name = self.text(node);
        self.give(name, node.start_byte(), Given::Anything, pattern);
    }
}
