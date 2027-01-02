//! The proofs that one file gives by itself.

use yw_code_model::digest::{Digest, Digester};
use yw_code_model::facts::{Declaration, DeclarationKind, FileFacts, LocalId};
use yw_code_model::gaps::GapReason;
use yw_code_model::names::{Language, RelativePath};

use crate::address::Lines;
use crate::found::{Doubt, Found, Gone};
use crate::lines::passage_of;
use crate::proof::{Level, Located, NoProof, Place, PlaceKind, Proof, Rules, that_it_exists};

/// The most places that are told when an address may mean several.
pub(crate) const MOST_TOLD: usize = 10;

/// A file that was read.
#[derive(Debug, Clone, Copy)]
pub struct ReadFile<'f> {
    pub path: &'f RelativePath,
    /// The digest of its bytes.
    pub content: Digest,
    pub facts: &'f FileFacts,
    /// Its text, where that is known.
    pub text: Option<&'f str>,
}

impl ReadFile<'_> {
    /// The file itself, or some lines of it. Without a level the usual one is meant.
    pub fn whole(&self, lines: Option<Lines>, level: Option<Level>) -> Located {
        let kind = PlaceKind::File;
        let level = level.unwrap_or_else(|| kind.usual_level());
        let proof = match (level, lines) {
            (Level::Exists, _) => Ok(that_it_exists(kind)),
            (Level::Text, None) => Ok(of_bytes(self.content)),
            (Level::Text, Some(lines)) => self
                .text
                .ok_or(NoProof::NoText)
                .and_then(|text| passage_of(text, lines).ok_or(NoProof::NoLines))
                .map(of_bytes),
            (Level::Signature | Level::Definition | Level::Behaviour, _) => {
                Err(NoProof::NoSuchLevel)
            }
        };
        Located {
            place: Place {
                path: self.path.clone(),
                symbol: None,
                kind,
                lines,
            },
            files: Some(self.content),
            proof,
        }
    }

    /// The symbol of these names, from the outer one to its own.
    pub fn symbol(&self, names: &[String], level: Option<Level>) -> Found {
        let called = called(self.facts, names);
        match called.as_slice() {
            [one] => Found::Here(self.located(one, level)),
            [] if is_read(self.facts) => Found::Gone(Gone::NoSymbol),
            [] => Found::Unsure(Doubt::Unread),
            several => Found::Unsure(Doubt::Several {
                places: several
                    .iter()
                    .take(MOST_TOLD)
                    .map(|one| self.place_of(one))
                    .collect(),
                more: several.len() > MOST_TOLD,
            }),
        }
    }

    /// The symbol at a place that was found before, by its full name in the file.
    pub fn again(&self, qualified: &str, level: Level) -> Found {
        let mut same = self.of_full_name(qualified);
        match (same.next(), same.next()) {
            (Some(one), None) => Found::Here(self.located(one, Some(level))),
            (Some(one), Some(other)) => Found::Unsure(Doubt::Several {
                places: vec![self.place_of(one), self.place_of(other)],
                more: same.next().is_some(),
            }),
            (None, _) if is_read(self.facts) => Found::Gone(Gone::NoSymbol),
            (None, _) => Found::Unsure(Doubt::Unread),
        }
    }

    /// The declarations of a full name. A block that gives a type its members is called as the type, and is no
    /// place of its own.
    pub(crate) fn of_full_name(&self, qualified: &str) -> impl Iterator<Item = &Declaration> {
        self.facts.declarations.iter().filter(move |one| {
            one.kind != DeclarationKind::Implementation
                && self.facts.qualified(one.id).as_deref() == Some(qualified)
        })
    }

    pub(crate) fn located(&self, one: &Declaration, level: Option<Level>) -> Located {
        let place = self.place_of(one);
        let level = level.unwrap_or_else(|| place.kind.usual_level());
        let of_facts = |digest| Proof {
            level,
            digest,
            rules: Rules::of_facts(&self.facts.grammar),
        };
        let proof = match level {
            Level::Exists => Ok(that_it_exists(place.kind)),
            Level::Text | Level::Behaviour => Err(NoProof::NoSuchLevel),
            Level::Signature => Ok(of_facts(signature_of(self.facts, one))),
            Level::Definition => Ok(of_facts(definition_of(one))),
        };
        Located {
            place,
            files: Some(self.content),
            proof,
        }
    }

    pub(crate) fn place_of(&self, one: &Declaration) -> Place {
        let line = |offset| self.facts.lines.place(offset).map(|place| place.line);
        // The end is behind the last byte, which may be the first one of the next line.
        let last = one.extent.end.saturating_sub(1).max(one.extent.start);
        let lines = line(one.extent.start).zip(line(last));
        Place {
            path: self.path.clone(),
            symbol: self.facts.qualified(one.id),
            kind: PlaceKind::Code(one.kind),
            lines: lines.map(|(first, last)| Lines { first, last }),
        }
    }
}

fn of_bytes(digest: Digest) -> Proof {
    Proof {
        level: Level::Text,
        digest,
        rules: Rules::of_bytes(),
    }
}

/// Whether all that the file declares is known.
pub(crate) fn is_read(facts: &FileFacts) -> bool {
    facts.language != Language::text() && unread_part(facts).is_none()
}

/// Why a part of a file was not read, so that it may declare more than is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnreadPart {
    Syntax,
    TooLarge,
    TooManyFacts,
    AdapterFailed,
}

/// Why a part of a file was not read, when one was not.
pub fn unread_part(facts: &FileFacts) -> Option<UnreadPart> {
    facts.gaps.iter().find_map(|gap| match gap.reason {
        GapReason::GrammarError => Some(UnreadPart::Syntax),
        GapReason::FileTooLarge => Some(UnreadPart::TooLarge),
        GapReason::TooManyFacts => Some(UnreadPart::TooManyFacts),
        GapReason::AdapterFailed => Some(UnreadPart::AdapterFailed),
        GapReason::UnknownLanguage
        | GapReason::TermTooLarge
        | GapReason::Conditional
        | GapReason::MacroCall
        | GapReason::DynamicName
        | GapReason::DynamicRegistration
        | GapReason::UnknownReceiver
        | GapReason::UnresolvedName
        | GapReason::MemberNotHere
        | GapReason::NotStated
        | GapReason::ExternalPackage
        | GapReason::SeveralTargets
        | GapReason::TypeCycle
        | GapReason::ConflictingEvidence
        | GapReason::NoSemanticIndex
        | GapReason::AdapterMissing
        | GapReason::AdapterSilent
        | GapReason::VersionUnknown
        | GapReason::BaseMoved
        | GapReason::NoSnapshot
        | GapReason::TextUnavailable
        | GapReason::Restricted
        | GapReason::OperationsUnread
        | GapReason::NamesUnread
        | GapReason::Other => None,
    })
}

/// The declarations of a file that these names mean, from the outer one to their own. A block that gives a
/// type its members counts as the type, and a function in which another one is written is no name before it.
/// What stands in nothing comes before what a type holds.
pub fn called<'f>(facts: &'f FileFacts, names: &[String]) -> Vec<&'f Declaration> {
    let Some((own, outer)) = names.split_last() else {
        return Vec::new();
    };
    let named = facts.declarations.iter().filter(|one| {
        one.name == *own && one.kind != DeclarationKind::Implementation && {
            let around = around(facts, one);
            around.ends_with(&outer.iter().map(String::as_str).collect::<Vec<_>>())
        }
    });
    let (held, free): (Vec<_>, Vec<_>) =
        named.partition(|one| outer.is_empty() && holder(facts, one.container).is_some());
    if free.is_empty() { held } else { free }
}

/// The names of what stands around a declaration in its file, the outermost first.
pub(crate) fn around<'f>(facts: &'f FileFacts, one: &'f Declaration) -> Vec<&'f str> {
    let mut names = Vec::new();
    let mut above = holder(facts, one.container);
    while let Some(holding) = above {
        names.push(holding.name.as_str());
        above = holder(facts, holding.container);
    }
    names.extend(one.module.iter().rev().map(String::as_str));
    names.reverse();
    names
}

/// What holds a declaration, whatever functions stand between the two.
pub fn holder(facts: &FileFacts, mut container: Option<LocalId>) -> Option<&Declaration> {
    loop {
        let above = facts.declaration(container?)?;
        if !above.kind.is_function() {
            return Some(above);
        }
        // What holds a declaration stands before it, so that this ends for facts nobody checked.
        container = above.container.filter(|next| *next < above.id);
    }
}

/// The digest of a declaration with its body.
pub fn definition_of(one: &Declaration) -> Digest {
    let mut digester = Digester::new();
    digester.part(one.signature.as_bytes());
    digester.part(one.body.as_bytes());
    digester.finish()
}

/// The digest of what those who use a declaration depend on. Of a type and of a module the members are a
/// part of it: those that it holds, and those that blocks of the same file give it under its own name alone.
fn signature_of(facts: &FileFacts, one: &Declaration) -> Digest {
    if !has_members(one.kind) {
        return one.signature;
    }
    let mut members: Vec<(&str, &str, Digest)> = facts
        .declarations
        .iter()
        .filter(|member| is_member(facts, one, member))
        .map(|member| (member.name.as_str(), member.kind.words(), member.signature))
        .collect();
    members.sort_unstable();
    let mut digester = Digester::new();
    digester.part(one.signature.as_bytes());
    for (name, kind, signature) in members {
        digester.part(name.as_bytes());
        digester.part(kind.as_bytes());
        digester.part(signature.as_bytes());
    }
    digester.finish()
}

fn is_member(facts: &FileFacts, of: &Declaration, member: &Declaration) -> bool {
    if of.kind == DeclarationKind::Module {
        let inside = member.module.split_last();
        return member.container.is_none()
            && inside.is_some_and(|(last, above)| *last == of.name && above == of.module);
    }
    let Some(container) = member.container else {
        return false;
    };
    container == of.id
        || facts.declaration(container).is_some_and(|block| {
            block.kind == DeclarationKind::Implementation
                && block.contract.is_none()
                && block.name == of.name
                && block.module == of.module
        })
}

const fn has_members(kind: DeclarationKind) -> bool {
    match kind {
        DeclarationKind::Type
        | DeclarationKind::Interface
        | DeclarationKind::Trait
        | DeclarationKind::Enum
        | DeclarationKind::Module => true,
        DeclarationKind::Function
        | DeclarationKind::Method
        | DeclarationKind::Field
        | DeclarationKind::Constant
        | DeclarationKind::Variant
        | DeclarationKind::Alias
        | DeclarationKind::Implementation
        | DeclarationKind::Other => false,
    }
}
