//! By what an operation of a document is known to be the same in another version of it.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use yw_code_model::digest::{Digest, Digester};

use super::document::{Document, REFERENCE};
use super::tree::{Node, NodeId};

/// How many parts are gone to for all operations of a document.
const MOST_STEPS: usize = 5_000_000;

/// The digests of the parts of a document.
pub(super) struct Contents<'d, 'f> {
    document: &'d Document<'f>,
    /// The digest of each part with what stands in it, where a reference is no more than its text.
    own: Vec<Digest>,
    /// The parts that references in and below a part lead to, by the text of the reference.
    referred: BTreeMap<NodeId, Rc<References<'d>>>,
    /// How many parts may still be gone to.
    left: usize,
    /// The digest of the whole document, once it stands for that of an operation.
    whole: Option<Digest>,
}

type References<'d> = BTreeMap<&'d str, NodeId>;

/// All that describes an operation.
#[derive(Debug, Clone, Copy)]
pub(super) struct Description<'p> {
    pub pieces: &'p [Piece],
    /// The list that names the ways to prove who asks. Each is described where the document keeps
    /// it under that name.
    pub security: Option<NodeId>,
}

/// A part of what describes an operation.
#[derive(Debug, Clone, Copy)]
pub(super) struct Piece {
    pub node: NodeId,
    /// Whether the value of a key describes something else.
    pub is_apart: fn(&str) -> bool,
}

impl Piece {
    pub(super) fn whole(node: NodeId) -> Self {
        Self {
            node,
            is_apart: |_| false,
        }
    }
}

impl<'d, 'f> Contents<'d, 'f> {
    pub(super) fn of(document: &'d Document<'f>) -> Self {
        let nodes = document.tree().nodes();
        let mut own: Vec<Digest> = Vec::with_capacity(nodes.size_hint().0);
        for node in nodes {
            let digest = digest_of(node, &own);
            own.push(digest);
        }
        Self {
            document,
            own,
            referred: BTreeMap::new(),
            left: MOST_STEPS,
            whole: None,
        }
    }

    /// The digest of a description and of all that it refers to inside the document. Neither the
    /// place of a part nor the order of the keys changes it.
    pub(super) fn digest(&mut self, description: Description<'_>) -> Digest {
        if let Some(digest) = self.followed(description) {
            return digest;
        }
        let document = self.document;
        *self.whole.get_or_insert_with(|| document.digest())
    }

    /// Whether the document holds so much that some digest is the one of all of it.
    pub(super) const fn is_cut(&self) -> bool {
        self.left == 0
    }

    fn followed(&mut self, description: Description<'_>) -> Option<Digest> {
        let mut digester = Digester::new();
        let mut queue = Vec::new();
        for piece in description.pieces {
            match self.document.tree().table(piece.node) {
                Some(table) => {
                    for (key, entry) in table {
                        self.step()?;
                        if !(piece.is_apart)(key) {
                            digester.part(key.as_bytes());
                            digester.part(self.own(entry.value)?.as_bytes());
                            queue.push(entry.value);
                        }
                    }
                }
                None => {
                    digester.part(self.own(piece.node)?.as_bytes());
                    queue.push(piece.node);
                }
            }
            // Where one piece ends and the next begins.
            digester.part(&[]);
        }
        for (name, scheme) in self.schemes(description.security)? {
            digester.part(name.as_bytes());
            digester.part(self.own(scheme)?.as_bytes());
            queue.push(scheme);
        }
        digester.part(&[]);
        let mut reached = References::new();
        while let Some(node) = queue.pop() {
            for (reference, target) in self.referred_from(node)?.iter() {
                self.step()?;
                if reached.insert(*reference, *target).is_none() {
                    queue.push(*target);
                }
            }
        }
        // With the reference to it, so that two parts which take each other's place are a change.
        for (reference, target) in reached {
            digester.part(reference.as_bytes());
            digester.part(self.own(target)?.as_bytes());
        }
        Some(digester.finish())
    }

    /// The ways to prove who asks that a list names and the document describes, by their names.
    fn schemes(&mut self, security: Option<NodeId>) -> Option<References<'d>> {
        let tree = self.document.tree();
        let mut found = References::new();
        let kept = tree.get(tree.root(), "components");
        let kept = kept.and_then(|entry| tree.get(entry.value, "securitySchemes"));
        let kept = kept.and_then(|entry| tree.table(entry.value));
        let listed = security.and_then(|security| tree.list(security));
        let (Some(kept), Some(listed)) = (kept, listed) else {
            return Some(found);
        };
        for one in listed {
            self.step()?;
            for name in tree.table(*one).into_iter().flat_map(BTreeMap::keys) {
                self.step()?;
                if let Some((name, entry)) = kept.get_key_value(name) {
                    found.insert(Cow::as_ref(name), entry.value);
                }
            }
        }
        Some(found)
    }

    fn own(&self, node: NodeId) -> Option<Digest> {
        self.own.get(node.place()).copied()
    }

    /// Counts a part that is gone to; none when there were too many.
    fn step(&mut self) -> Option<()> {
        self.left = self.left.saturating_sub(1);
        (self.left > 0).then_some(())
    }

    fn referred_from(&mut self, node: NodeId) -> Option<Rc<References<'d>>> {
        if let Some(known) = self.referred.get(&node) {
            return Some(Rc::clone(known));
        }
        let document = self.document;
        let mut found = References::new();
        let mut seen = BTreeSet::from([node]);
        let mut queue = vec![node];
        while let Some(next) = queue.pop() {
            self.step()?;
            match document.tree().node(next)? {
                Node::Text(_) | Node::Other(_) | Node::Nothing => {}
                Node::List(items) => {
                    queue.extend(items.iter().filter(|item| seen.insert(**item)));
                }
                Node::Table(table) => {
                    let reference = document.tree().text_of(next, REFERENCE);
                    let target = reference.and_then(|own| Some((own, document.part_at(own)?.node)));
                    found.extend(target);
                    let values = table.values().map(|entry| entry.value);
                    queue.extend(values.filter(|value| seen.insert(*value)));
                }
            }
        }
        let found = Rc::new(found);
        self.referred.insert(node, Rc::clone(&found));
        Some(found)
    }
}

/// The digest of a part by those of the parts that it holds, which stand before it.
fn digest_of(node: &Node<'_>, before: &[Digest]) -> Digest {
    let mut digester = Digester::new();
    let hold = |digester: &mut Digester, held: NodeId| {
        if let Some(digest) = before.get(held.place()) {
            digester.part(digest.as_bytes());
        }
    };
    match node {
        Node::Text(text) => {
            digester.part(b"text").part(text.as_bytes());
        }
        Node::Other(text) => {
            digester.part(b"other").part(text.as_bytes());
        }
        Node::Nothing => {
            digester.part(b"nothing");
        }
        Node::List(items) => {
            digester.part(b"list");
            for item in items {
                hold(&mut digester, *item);
            }
        }
        Node::Table(table) => {
            digester.part(b"table");
            for (key, entry) in table {
                digester.part(key.as_bytes());
                hold(&mut digester, entry.value);
            }
        }
    }
    digester.finish()
}
