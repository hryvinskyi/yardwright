//! Where a name may lead, collected place by place.

use yw_code_model::facts::{Candidate, Condition, ModuleRef, NameGround, NamePath};

use super::limits::{MOST_CANDIDATES, MOST_SEGMENTS, is_name, shortened};

/// Collects the places that a name may lead to by the rules of its language: what the file declares
/// or imports, what a module gives as a whole, what the language brings along.
///
/// A name leads nowhere when one of its places could not be kept, because it would then be told as
/// surer than it is.
#[derive(Debug)]
pub struct NamePathBuilder {
    written: String,
    candidates: Vec<Candidate>,
    /// Whether a place was left out.
    incomplete: bool,
}

impl NamePathBuilder {
    /// A name as the text writes it, with its qualifiers.
    pub fn new(written: &str) -> Self {
        Self {
            written: shortened(written),
            candidates: Vec::new(),
            incomplete: false,
        }
    }

    /// Adds a place. A rank says how early the language asks for it, the lowest first.
    #[must_use]
    pub fn candidate(
        mut self,
        ground: NameGround,
        rank: u8,
        module: ModuleRef,
        name: &str,
        conditions: &[Condition],
    ) -> Self {
        if !is_name(name) || !is_kept(&module) || self.candidates.len() == MOST_CANDIDATES {
            self.incomplete = true;
            return self;
        }
        let candidate = Candidate {
            module,
            name: name.to_owned(),
            ground,
            rank,
            conditions: conditions.to_vec(),
        };
        if !self.candidates.contains(&candidate) {
            self.candidates.push(candidate);
        }
        self
    }

    /// The name with its places.
    pub fn build(self) -> NamePath {
        NamePath {
            candidates: if self.incomplete {
                Vec::new()
            } else {
                self.candidates
            },
            written: self.written,
        }
    }
}

fn is_kept(module: &ModuleRef) -> bool {
    let (package, segments) = match module {
        ModuleRef::Tree(segments)
        | ModuleRef::Root(segments)
        | ModuleRef::Absolute(segments)
        | ModuleRef::Named(segments) => (None, segments),
        ModuleRef::Package { name, path } => (Some(name), path),
    };
    segments.len() <= MOST_SEGMENTS
        && package
            .into_iter()
            .chain(segments)
            .all(|name| is_name(name))
}
