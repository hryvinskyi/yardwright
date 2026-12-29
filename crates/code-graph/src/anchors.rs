//! Check explicit references to declarations without recording a review or editing a note.
use crate::git::{Census, allowed};
use crate::syntax::{Language, Parsers};
use crate::{Error, Graph, Result, View, hex};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;
use tree_sitter::Node;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Part {
    Signature,
    Definition,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Anchor {
    pub id: String,
    pub path: String,
    pub symbol: String,
    pub part: Part,
}

impl Anchor {
    pub fn read(path: &Path) -> Result<Vec<Self>> {
        let file = File::open(path)?;
        let mut bytes = Vec::new();
        const MAX: u64 = 2 * 1024 * 1024;
        BufReader::new(file).take(MAX + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX {
            return Err(Error::Anchors);
        }
        serde_json::from_slice(&bytes).map_err(|_| Error::Anchors)
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Evidence {
    Matched {
        line: usize,
        column: usize,
        start: usize,
        end: usize,
        sha256: String,
    },
    Missing {
        reason: &'static str,
    },
    Uncertain {
        reason: &'static str,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Unchanged,
    Changed,
    Missing,
    Uncertain,
}

#[derive(Debug, Serialize)]
pub struct AnchorCheck {
    pub reference: Anchor,
    pub verdict: Verdict,
    pub before: Evidence,
    pub after: Evidence,
}

#[derive(Debug, Serialize)]
pub struct AnchorReport {
    pub base: Census,
    pub current: Census,
    pub checks: Vec<AnchorCheck>,
    pub all_unchanged: bool,
}

fn compare(before: &Evidence, after: &Evidence) -> Verdict {
    match (before, after) {
        (Evidence::Matched { sha256: a, .. }, Evidence::Matched { sha256: b, .. }) => {
            if a == b {
                Verdict::Unchanged
            } else {
                Verdict::Changed
            }
        }
        (Evidence::Matched { .. }, Evidence::Missing { .. }) => Verdict::Missing,
        (Evidence::Missing { .. } | Evidence::Uncertain { .. }, _)
        | (_, Evidence::Uncertain { .. }) => Verdict::Uncertain,
    }
}

// Hash the tree shape and terminal tokens. Preserve literal contents and macro token spacing.
fn syntax_digest(node: Node<'_>, data: &[u8], end: usize, lang: Language) -> String {
    let mut hash = Sha256::new();
    hash.update(lang.name().as_bytes());
    if !matches!(lang, Language::Rust | Language::Php) {
        hash.update(&data[node.start_byte()..end]);
        return hex(&hash.finalize());
    }
    let mut cursor = node.walk();
    'visit: loop {
        let here = cursor.node();
        if here.start_byte() >= end {
            break;
        }
        hash.update([1]);
        hash.update(here.kind_id().to_le_bytes());
        let opaque = matches!(
            here.kind(),
            "string"
                | "string_literal"
                | "raw_string_literal"
                | "encapsed_string"
                | "heredoc"
                | "nowdoc"
                | "token_tree"
                | "macro_invocation"
        );
        if !opaque && cursor.goto_first_child() {
            continue;
        }
        let token = &data[here.start_byte()..here.end_byte().min(end)];
        hash.update((token.len() as u64).to_le_bytes());
        hash.update(token);
        loop {
            hash.update([0]);
            if cursor.goto_next_sibling() {
                continue 'visit;
            }
            if !cursor.goto_parent() {
                break 'visit;
            }
        }
    }
    hex(&hash.finalize())
}

fn selected(node: Node<'_>, data: &[u8], lang: Language, part: Part) -> Evidence {
    let body = node.child_by_field_name("body").or_else(|| {
        node.child_by_field_name("value")
            .and_then(|v| v.child_by_field_name("body"))
    });
    let end = match (part, body) {
        (Part::Signature, Some(b)) => b.start_byte(),
        (Part::Definition, None) => {
            return Evidence::Uncertain {
                reason: "no_implementation",
            };
        }
        (Part::Definition, Some(_)) | (Part::Signature, None) => node.end_byte(),
    };
    let mut first = node;
    if lang == Language::Rust {
        while let Some(prev) = first
            .prev_named_sibling()
            .filter(|n| n.kind() == "attribute_item")
        {
            first = prev;
        }
    }
    let mut outer = node;
    while let Some(parent) = outer.parent().filter(|p| {
        matches!(
            p.kind(),
            "export_statement"
                | "decorated_definition"
                | "lexical_declaration"
                | "variable_declaration"
        )
    }) {
        outer = parent;
        first = parent;
    }
    let mut hash = Sha256::new();
    hash.update(b"yw-code-anchor-v1");
    hash.update(&data[first.start_byte()..node.start_byte()]);
    hash.update(syntax_digest(node, data, end, lang));
    let at = first.start_position();
    Evidence::Matched {
        line: at.row + 1,
        column: at.column + 1,
        start: first.start_byte(),
        end,
        sha256: hex(&hash.finalize()),
    }
}

type Requests<'a> = BTreeMap<&'a str, BTreeMap<&'a str, Vec<usize>>>;

impl Graph {
    /// Compare only the cited declarations. Keep the two Git inputs and each verdict independent.
    pub fn check_anchors(
        &self,
        base: &str,
        view: &View,
        anchors: &[Anchor],
    ) -> Result<AnchorReport> {
        if anchors.is_empty() || anchors.len() > 4096 {
            return Err(Error::Anchors);
        }
        let mut requested = Requests::new();
        for (i, a) in anchors.iter().enumerate() {
            if !allowed(&a.path)
                || [&a.id, &a.symbol].iter().any(|s| {
                    s.trim().is_empty() || s.len() > 1024 || s.chars().any(char::is_control)
                })
            {
                return Err(Error::Anchors);
            }
            requested
                .entry(&a.path)
                .or_default()
                .entry(&a.symbol)
                .or_default()
                .push(i);
        }
        let base_view = View::Revision(base.to_owned());
        let initial = self.census(&base_view)?;
        let current = self.census(view)?;
        let mut parsers = Parsers::default();
        let before = self.evidence(&initial, &requested, anchors, &mut parsers)?;
        let after = self.evidence(&current, &requested, anchors, &mut parsers)?;
        if self.repo.revision(base)? != initial.revision || self.census(view)? != current {
            return Err(Error::Moved);
        }
        let checks = anchors
            .iter()
            .cloned()
            .zip(before)
            .zip(after)
            .map(|((reference, before), after)| {
                let verdict = compare(&before, &after);
                AnchorCheck {
                    reference,
                    before,
                    after,
                    verdict,
                }
            })
            .collect::<Vec<_>>();
        let all_unchanged = checks.iter().all(|c| c.verdict == Verdict::Unchanged);
        Ok(AnchorReport {
            base: initial,
            current,
            checks,
            all_unchanged,
        })
    }

    fn evidence(
        &self,
        census: &Census,
        requested: &Requests<'_>,
        anchors: &[Anchor],
        parsers: &mut Parsers,
    ) -> Result<Vec<Evidence>> {
        let mut result = vec![
            Evidence::Missing {
                reason: "symbol_not_found"
            };
            anchors.len()
        ];
        let mut batch = None;
        for (&path, symbols) in requested {
            let mut mark = |e: Evidence| {
                for &index in symbols.values().flatten() {
                    result[index] = e.clone()
                }
            };
            let Some(entry) = census.files.get(path) else {
                mark(if Language::of(path).is_none() {
                    Evidence::Uncertain {
                        reason: "unsupported_language",
                    }
                } else if census.unreadable.contains(path) {
                    Evidence::Uncertain {
                        reason: "excluded_file",
                    }
                } else {
                    Evidence::Missing {
                        reason: "file_not_in_view",
                    }
                });
                continue;
            };
            let Some(bytes) = self.repo.read(&entry.src, path, &mut batch)? else {
                mark(Evidence::Uncertain {
                    reason: "too_large",
                });
                continue;
            };
            let (facts, tree) = parsers.analyze(entry.lang, path, &bytes)?;
            if let Some(reason) = facts.issue {
                mark(Evidence::Uncertain { reason });
                continue;
            }
            let tree = tree.ok_or(Error::Parser)?;
            let mut matches = BTreeMap::new();
            for d in facts.defs {
                if !matches!(d.kind, "method" | "function") {
                    continue;
                }
                let name = if d.owner.is_empty() {
                    d.name
                } else {
                    format!("{}::{}", d.owner, d.name)
                };
                if symbols.contains_key(name.as_str()) {
                    matches
                        .entry(name)
                        .and_modify(|candidate| *candidate = None)
                        .or_insert(Some(d.span));
                }
            }
            for (name, span) in matches {
                let indices = &symbols[name.as_str()];
                let node = span.and_then(|(start, end)| {
                    tree.root_node().descendant_for_byte_range(start, end)
                });
                for part in [Part::Signature, Part::Definition] {
                    let mut evidence = None;
                    for &index in indices.iter().filter(|&&i| anchors[i].part == part) {
                        result[index] = evidence
                            .get_or_insert_with(|| match node {
                                None => Evidence::Uncertain {
                                    reason: "ambiguous_declaration",
                                },
                                Some(n) => selected(n, &bytes, entry.lang, part),
                            })
                            .clone();
                    }
                }
            }
        }
        Ok(result)
    }
}
