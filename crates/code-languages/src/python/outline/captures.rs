//! The names that the patterns of a `match` take a value in.

use tree_sitter::Node;

use super::super::written::parts;
use super::Reading;
use super::names::What;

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
                        let own = self.text(*name);
                        self.bind(own, What::Value, name.start_byte());
                    }
                }
                "identifier" => {}
                "as_pattern" | "splat_pattern" => {
                    for child in parts(node) {
                        if child.kind() == "identifier" {
                            let own = self.text(child);
                            self.bind(own, What::Value, child.start_byte());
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
}
