//! Which definitions of a snapshot can be found by meaning, and the text by which each is compared.

use yw_code_engine::{package_of, stands_among_tests};
use yw_code_model::digest::Digest;
use yw_code_model::facts::{Declaration, DeclarationKind, FileFacts, Visibility};
use yw_code_model::names::words_in;
use yw_code_model::packages::Package;
use yw_code_model::reader::{SourceFile, SymbolId};

/// A definition with the text that says what it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Described {
    pub definition: SymbolId,
    pub text: String,
}

/// The definitions that were chosen so far. Whatever the order of kinds in the files is, the same
/// ones are chosen of the same files.
#[derive(Debug, Default)]
pub(crate) struct Choice {
    /// Functions, methods and types.
    first: Vec<Described>,
    /// Constants, modules and what else has a name of its own.
    rest: Vec<Described>,
    /// How many there are in all.
    seen: u64,
}

impl Described {
    /// The digest by which the vector of the text is kept.
    pub fn digest(&self) -> Digest {
        Digest::of(self.text.as_bytes())
    }
}

impl Choice {
    /// Looks through a file. The files come in the order of their paths, and `most` definitions are
    /// kept.
    pub fn add(&mut self, file: &SourceFile, facts: &FileFacts, packages: &[Package], most: usize) {
        if stands_among_tests(packages, &file.path) {
            return;
        }
        let package = package_of(packages, &file.path).map(|package| package.name.as_str());
        let mut declarations: Vec<&Declaration> = facts.declarations.iter().collect();
        declarations.sort_by_key(|declaration| (declaration.site.span.start, declaration.id));
        for declaration in declarations {
            if declaration.test || declaration.visibility == Visibility::Private {
                continue;
            }
            let kept = match declaration.kind {
                DeclarationKind::Function
                | DeclarationKind::Method
                | DeclarationKind::Type
                | DeclarationKind::Interface
                | DeclarationKind::Trait
                | DeclarationKind::Enum
                | DeclarationKind::Alias => &mut self.first,
                DeclarationKind::Constant
                | DeclarationKind::Variant
                | DeclarationKind::Module
                | DeclarationKind::Other => &mut self.rest,
                DeclarationKind::Field | DeclarationKind::Implementation => continue,
            };
            let Some(qualified) = facts.qualified(declaration.id) else {
                continue;
            };
            self.seen += 1;
            if kept.len() < most {
                kept.push(Described {
                    definition: SymbolId {
                        file: file.id,
                        local: declaration.id,
                    },
                    text: text_of(declaration.kind, &qualified, package),
                });
            }
        }
    }

    /// Takes in what was chosen of the files behind these.
    pub fn join(&mut self, more: Self, most: usize) {
        for (kept, more) in [(&mut self.first, more.first), (&mut self.rest, more.rest)] {
            kept.extend(more);
            kept.truncate(most);
        }
        self.seen += more.seen;
    }

    /// At most `most` of them, functions, methods and types first, and how many are left out.
    pub fn end(self, most: usize) -> (Vec<Described>, u64) {
        let mut chosen = self.first;
        chosen.extend(self.rest);
        chosen.truncate(most);
        let kept = u64::try_from(chosen.len()).unwrap_or(u64::MAX);
        (chosen, self.seen.saturating_sub(kept))
    }
}

/// What the model reads of a definition: what it is, the words of its name and of what holds it,
/// and the package. Nothing of the code itself is in it, and neither is the path.
fn text_of(kind: DeclarationKind, qualified: &str, package: Option<&str>) -> String {
    let words = words_in(qualified).join(" ");
    let mut text = format!("{} {words}", kind.words());
    if let Some(package) = package {
        text.push_str(" in ");
        text.push_str(package);
    }
    text
}
