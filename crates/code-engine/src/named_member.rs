//! The member that a type has under a name, whoever declares it.

use std::collections::BTreeSet;
use std::sync::Arc;

use yw_code_model::gaps::Gap;
use yw_code_model::reader::{DeclarationRow, GraphReader, SymbolId, Used};

use crate::engine::Engine;
use crate::error::EngineError;
use crate::evaluation::Spot;
use crate::shadows::{Member, Side};
use crate::trail::Leads;
use crate::values::DeclaredType;
use crate::wanted::Wanted;

/// What a type has under a name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedMember {
    /// The declarations that may be meant, those of the values of the type before those of the type
    /// itself.
    pub rows: Vec<DeclarationRow>,
    /// What leaves a doubt about them, or about there being none.
    pub gaps: Vec<Gap>,
    /// What the answer rests on. It holds until one of these changes.
    pub used: BTreeSet<Used>,
}

impl<R: GraphReader + ?Sized> Engine<'_, R> {
    /// What a type has under a name: what it declares, or else what it gets from the types that it stands
    /// under.
    ///
    /// # Errors
    /// [`EngineError`] when there is no such declaration, or the question could not be answered.
    pub fn member_named(&self, of: SymbolId, name: &str) -> Result<NamedMember, EngineError> {
        let question = self.question();
        let row = question.lookups.declaration(of)?;
        let row = row.ok_or(EngineError::NoSuchDeclaration)?;
        let at = Spot::of_declaration(&row);
        let of = DeclaredType::bare(Arc::clone(&row));
        let mut told = Leads::default();
        let mut lacking = Leads::default();
        for side in [Side::Object, Side::Class] {
            let sought = Member {
                name,
                wanted: Wanted::Anything,
                of: side,
            };
            let leads = question.nearest(&of, sought, &at)?;
            // What a base elsewhere may have on one side says nothing against a find on the other.
            if leads.found.is_empty() {
                lacking.join(leads);
            } else {
                told.join(leads);
            }
        }
        if told.found.is_empty() {
            told = lacking;
        }
        told.merge();
        let doubts = told.found.iter().flat_map(|lead| lead.trail.doubts());
        let missing = told.missing.iter().map(|missing| missing.gap.clone());
        let mut gaps = Vec::new();
        for gap in doubts.chain(missing) {
            if !gaps.contains(&gap) {
                gaps.push(gap);
            }
        }
        Ok(NamedMember {
            rows: told.found.iter().map(|lead| (*lead.row).clone()).collect(),
            gaps,
            used: question.lookups.rested_on(),
        })
    }
}
