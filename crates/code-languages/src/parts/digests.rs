//! The digests by which a change of a declaration is told.
//!
//! They are taken of the tokens: neither white space nor a comment has a part in them, and a literal
//! is taken as it stands. A declaration inside another one counts there by its name and its own
//! digests, so every token is read once however deep declarations stand in each other.

#[cfg(test)]
#[path = "digests_tests.rs"]
mod tests;

use std::collections::HashMap;

use tree_sitter::Node;
use yw_code_model::digest::{Digest, Digester};
use yw_code_model::facts::{Declaration, DeclarationKind};
use yw_code_model::reader::Budget;
use yw_code_model::terms::Term;

use super::terms::{is_all_stated, without_places};
use super::walk::{Open, Visitor, Walked, Way, walk};

/// What a node is for the digests of the declaration around it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Portion {
    /// A declaration of its own.
    Declaration,
    /// The name of the declaration, which has no part in its own digests.
    Name,
    /// What only the declaration itself depends on.
    Body,
    /// The members, each a declaration that is told by itself. What stands among them and is none
    /// has no name to be told by, so it counts for the signature of what holds them.
    Members,
    /// Something before a declaration that belongs to it.
    Attribute,
    /// A literal: one token, with every character in it.
    Literal,
    /// A token that says something only when more than a closing bracket follows it, as the comma
    /// after the last argument says nothing.
    Separator,
    /// A comment, or a token that says nothing wherever it stands.
    Nothing,
    /// Something that ends by itself, by whatever sign or by none. Its tokens are one part, so that
    /// they are told from the same ones that end at another place.
    Whole,
    /// Tokens of the part that the node above it belongs to.
    Tokens,
}

/// The digests of one declaration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Digested {
    /// Of what its users depend on.
    pub signature: Digest,
    /// Of the rest.
    pub body: Digest,
    /// How many tokens the rest has.
    pub tokens: u32,
}

/// Says what a node is, given its field and the node above it.
pub type PortionOf<'p, 't> = dyn Fn(Node<'t>, Option<&str>, Option<Node<'t>>) -> Portion + 'p;

/// The digests of the declarations of a tree, by the id of the node of each. None when the
/// budget ended the walk.
pub fn digests<'t>(
    root: Node<'t>,
    text: &str,
    portion: &PortionOf<'_, 't>,
    budget: &dyn Budget,
) -> Option<HashMap<usize, Digested>> {
    let mut reading = Reading {
        text,
        portion,
        found: HashMap::new(),
        declarations: Vec::new(),
        parts: Vec::new(),
        attributes: None,
        wholes: Vec::new(),
    };
    match walk(root, &mut reading, budget) {
        Walked::Whole | Walked::Ended => Some(reading.found),
        Walked::Stopped => None,
    }
}

/// The digest of a signature together with types that its users depend on and that no token of the
/// declaration states: a result that was inferred, or what a comment says of it. Where the types are
/// stated has no part in it.
pub fn with_types<'a>(signature: Digest, terms: impl IntoIterator<Item = &'a Term>) -> Digest {
    let mut digester = Digester::new();
    digester.part(signature.as_bytes());
    for term in terms {
        // A type is written as JSON without fail; what else would be told is as good a part.
        let written = serde_json::to_vec(&without_places(term));
        digester.part(&written.unwrap_or_else(|error| error.to_string().into_bytes()));
    }
    digester.finish()
}

/// Gives a declaration the digests of its text. What its users see of it that no token of it states
/// counts as signature too: the types of its parameters and of its result that a comment states or
/// that were found, whether something else may stand under its name, and `more`.
pub fn tell_digests(own: &mut Declaration, found: Option<Digested>, more: &[Term]) {
    if let Some(found) = found {
        own.signature = found.signature;
        own.body = found.body;
        own.tokens = found.tokens;
    }
    let parameters = own.parameters.iter().map(|parameter| &parameter.term);
    let told: Vec<&Term> = parameters
        .chain([&own.result])
        .filter(|term| !is_all_stated(term))
        .chain(more)
        .collect();
    if !told.is_empty() {
        own.signature = with_types(own.signature, told);
    }
    // Whether its name goes on standing for it may be said anywhere in the file.
    if own.rebound {
        let mut digester = Digester::new();
        digester.part(own.signature.as_bytes());
        digester.part(b"rebound");
        own.signature = digester.finish();
    }
}

/// The type of a constant, for `more` of [`tell_digests`]. What it is given may say it, which is no
/// part of its signature, however firm the type is.
pub fn found_type(own: &Declaration) -> Vec<Term> {
    let is_constant = own.kind == DeclarationKind::Constant;
    is_constant
        .then(|| own.result.clone())
        .into_iter()
        .collect()
}

/// The part of a declaration that tokens belong to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Signature,
    Body,
    Members,
    /// Attributes of something that comes yet.
    Attributes,
    /// Something that ends by itself.
    Whole,
}

/// Tokens that were read.
#[derive(Default)]
struct Tokens<'s> {
    digester: Digester,
    count: u32,
    /// A separator behind which nothing was read yet.
    separator: Option<&'s str>,
}

/// A declaration that the walk is inside of.
struct Declared<'s> {
    name: &'s str,
    signature: Tokens<'s>,
    body: Tokens<'s>,
}

struct Reading<'s, 'p, 't> {
    text: &'s str,
    portion: &'p PortionOf<'p, 't>,
    found: HashMap<usize, Digested>,
    declarations: Vec<Declared<'s>>,
    /// The part of each node that the walk is inside of.
    parts: Vec<Part>,
    /// Attributes, and how deep they stand.
    attributes: Option<(usize, Tokens<'s>)>,
    /// What the walk is inside of that ends by itself, each with the part that it is in: `Members`
    /// for all that stands among members without a name.
    wholes: Vec<(Part, Tokens<'s>)>,
}

impl<'s> Tokens<'s> {
    fn token(&mut self, text: &'s str) {
        if matches!(text, ")" | "]" | "}" | ">") {
            self.separator = None;
        }
        self.add(text.as_bytes(), 1);
    }

    fn add(&mut self, bytes: &[u8], count: u32) {
        if let Some(separator) = self.separator.take() {
            self.digester.part(separator.as_bytes());
            self.count = self.count.saturating_add(1);
        }
        self.digester.part(bytes);
        self.count = self.count.saturating_add(count);
    }

    fn add_all(&mut self, other: Self) {
        let count = other.count;
        self.add(other.digester.finish().as_bytes(), count);
    }
}

impl<'s> Reading<'s, '_, '_> {
    fn text(&self, node: Node<'_>) -> &'s str {
        self.text.get(node.byte_range()).unwrap_or_default()
    }

    /// Whether the walk stands right among the members of a declaration.
    fn is_among_members(&self) -> bool {
        self.parts.last() == Some(&Part::Members) && !self.declarations.is_empty()
    }

    /// Whether it stands in something among the members that is no declaration itself.
    fn is_in_nameless(&self) -> bool {
        let around = self.wholes.last().map(|(around, _)| *around);
        self.parts.last() == Some(&Part::Whole) && around == Some(Part::Members)
    }

    /// Where something goes that is counted as one part, which among members is the signature.
    fn tokens_of_parts(&mut self) -> Option<&mut Tokens<'s>> {
        if self.is_among_members() {
            return self.declarations.last_mut().map(|own| &mut own.signature);
        }
        self.tokens()
    }

    /// Where the tokens of this moment go; nowhere among members and outside a declaration.
    fn tokens(&mut self) -> Option<&mut Tokens<'s>> {
        match self.parts.last()? {
            Part::Signature => self.declarations.last_mut().map(|own| &mut own.signature),
            Part::Body => self.declarations.last_mut().map(|own| &mut own.body),
            Part::Attributes => self.attributes.as_mut().map(|(_, tokens)| tokens),
            Part::Whole => self.wholes.last_mut().map(|(_, tokens)| tokens),
            Part::Members => None,
        }
    }

    /// The attributes that stand right before this place.
    fn attributes_here(&mut self) -> Option<Tokens<'s>> {
        let depth = self.parts.len();
        self.attributes
            .take_if(|(own, _)| *own == depth)
            .map(|(_, tokens)| tokens)
    }

    /// Counts attributes that no declaration follows as tokens like others.
    fn settle_attributes(&mut self) {
        if let Some(attributes) = self.attributes_here()
            && let Some(tokens) = self.tokens_of_parts()
        {
            tokens.add_all(attributes);
        }
    }

    /// The part of the nodes inside a node.
    fn part(&mut self, portion: Portion) -> Part {
        let own = self.parts.last().copied().unwrap_or(Part::Members);
        match portion {
            Portion::Declaration => {
                let mut signature = Tokens::default();
                if let Some(attributes) = self.attributes_here() {
                    signature.add_all(attributes);
                }
                self.declarations.push(Declared {
                    name: "",
                    signature,
                    body: Tokens::default(),
                });
                Part::Signature
            }
            Portion::Attribute => {
                let depth = self.parts.len();
                if self
                    .attributes
                    .as_ref()
                    .is_none_or(|(own, _)| *own != depth)
                {
                    self.attributes = Some((depth, Tokens::default()));
                }
                Part::Attributes
            }
            Portion::Whole if own != Part::Members => {
                let around = match (own, self.wholes.last()) {
                    (Part::Whole, Some((around, _))) => *around,
                    _ => own,
                };
                self.wholes.push((around, Tokens::default()));
                Part::Whole
            }
            // What stands in the body already is there in its place.
            Portion::Body if own == Part::Whole && self.is_in_body() => own,
            Portion::Body => Part::Body,
            Portion::Members => Part::Members,
            Portion::Name
            | Portion::Literal
            | Portion::Separator
            | Portion::Nothing
            | Portion::Whole
            | Portion::Tokens => own,
        }
    }

    /// Whether what ends by itself, and holds this place, stands in the body of a declaration.
    fn is_in_body(&self) -> bool {
        let around = self.wholes.last().map(|(around, _)| *around);
        around == Some(Part::Body)
    }

    /// Ends the innermost of what ends by itself, and counts it as one part where it stands. One
    /// that has no token of its own, as it only holds declarations, says nothing.
    fn finish_whole(&mut self) {
        if let Some((_, own)) = self.wholes.pop()
            && own.count > 0
            && let Some(tokens) = self.tokens_of_parts()
        {
            tokens.add_all(own);
        }
    }

    /// Ends the innermost declaration, and counts it in the one around it.
    fn finish(&mut self, node: Node<'_>) {
        let Some(own) = self.declarations.pop() else {
            return;
        };
        let digested = Digested {
            tokens: own.body.count,
            signature: own.signature.digester.finish(),
            body: own.body.digester.finish(),
        };
        self.found.insert(node.id(), digested);
        // One that stands among the members under a condition is a member all the same.
        if self.is_in_nameless() {
            return;
        }
        if let Some(tokens) = self.tokens() {
            tokens.token(own.name);
            tokens.add(digested.signature.as_bytes(), own.signature.count);
            tokens.add(digested.body.as_bytes(), own.body.count);
        }
    }
}

impl<'t> Visitor<'t> for Reading<'_, '_, 't> {
    type Gives = ();

    fn enter(
        &mut self,
        node: Node<'t>,
        field: Option<&'t str>,
        above: Option<&Open<'t, ()>>,
    ) -> Way<'t> {
        let portion = (self.portion)(node, field, above.map(|above| above.node));
        let text = self.text(node);
        let is_nameless = match portion {
            Portion::Literal | Portion::Whole | Portion::Tokens => {
                node.is_named() && self.is_among_members()
            }
            Portion::Declaration
            | Portion::Name
            | Portion::Body
            | Portion::Members
            | Portion::Attribute
            | Portion::Separator
            | Portion::Nothing => false,
        };
        if is_nameless {
            self.settle_attributes();
            self.wholes.push((Part::Members, Tokens::default()));
            self.parts.push(Part::Whole);
            if portion != Portion::Literal && node.child_count() > 0 {
                return Way::Into;
            }
            if let Some(tokens) = self.tokens() {
                tokens.token(text);
            }
            self.parts.pop();
            self.finish_whole();
            return Way::Past;
        }
        match portion {
            Portion::Nothing => {
                // The attributes before a statement that says nothing belong to it, and not to what
                // follows. A comment may stand between them and what they belong to.
                if node.is_named() && !node.is_extra() {
                    self.attributes_here();
                }
                return Way::Past;
            }
            Portion::Declaration | Portion::Attribute => {}
            Portion::Name => {
                if let Some(own) = self.declarations.last_mut() {
                    own.name = text;
                }
                return Way::Past;
            }
            Portion::Separator => {
                if let Some(tokens) = self.tokens() {
                    tokens.separator = Some(text);
                }
                return Way::Past;
            }
            Portion::Body | Portion::Members | Portion::Literal | Portion::Tokens => {
                self.settle_attributes();
                if portion == Portion::Literal || node.child_count() == 0 {
                    let part = self.part(portion);
                    self.parts.push(part);
                    if let Some(tokens) = self.tokens() {
                        tokens.token(text);
                    }
                    self.parts.pop();
                    return Way::Past;
                }
            }
            Portion::Whole => self.settle_attributes(),
        }
        let part = self.part(portion);
        self.parts.push(part);
        if node.child_count() == 0
            && let Some(tokens) = self.tokens()
        {
            tokens.token(text);
        }
        Way::Into
    }

    fn leave(&mut self, left: Open<'t, ()>, above: Option<&Open<'t, ()>>) -> Option<()> {
        self.settle_attributes();
        let part = self.parts.pop();
        if part == Some(Part::Whole) && self.is_among_members() {
            self.finish_whole();
            return None;
        }
        let above = above.map(|above| above.node);
        match (self.portion)(left.node, left.field, above) {
            Portion::Declaration => self.finish(left.node),
            Portion::Whole if part == Some(Part::Whole) => self.finish_whole(),
            Portion::Name
            | Portion::Body
            | Portion::Members
            | Portion::Attribute
            | Portion::Literal
            | Portion::Separator
            | Portion::Nothing
            | Portion::Whole
            | Portion::Tokens => {}
        }
        None
    }
}
