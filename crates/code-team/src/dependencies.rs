//! The ports a composition root hands to the use cases of this crate.

use std::sync::Arc;

use yw_app::ports::{Clock, Meaning, Pacer, Store};
use yw_code_model::publication::{DeclarationVectors, SnapshotArchive, SnapshotReads};
use yw_domain::hot_rule::HotRuleRegistry;

use crate::blocking::Blocking;
use crate::checking::Checks;

/// Everything a use case of this crate is built from. Its clones share the list of the publications
/// that are being checked, so every use case of one server is built from clones of one value.
#[derive(Clone)]
pub struct Dependencies {
    pub(crate) store: Arc<dyn Store>,
    pub(crate) clock: Arc<dyn Clock>,
    pub(crate) pacer: Arc<dyn Pacer>,
    pub(crate) hot_rules: Arc<HotRuleRegistry>,
    pub(crate) archive: Arc<dyn SnapshotArchive>,
    pub(crate) reads: Arc<dyn SnapshotReads>,
    pub(crate) vectors: Arc<dyn DeclarationVectors>,
    pub(crate) meaning: Meaning,
    pub(crate) blocking: Arc<dyn Blocking>,
    pub(crate) checks: Checks,
}

impl Dependencies {
    /// The records, the clocks and the hot-rule kinds of the other use cases, with the archive of
    /// the graphs and the threads on which it is used, and the model by which definitions are
    /// compared.
    pub fn new(
        app: &yw_app::Dependencies,
        archive: Arc<dyn SnapshotArchive>,
        reads: Arc<dyn SnapshotReads>,
        vectors: Arc<dyn DeclarationVectors>,
        blocking: Arc<dyn Blocking>,
        meaning: Meaning,
    ) -> Self {
        Self {
            store: app.store.clone(),
            clock: app.clock.clone(),
            pacer: app.pacer.clone(),
            hot_rules: app.hot_rules.clone(),
            archive,
            reads,
            vectors,
            meaning,
            blocking,
            checks: Checks::default(),
        }
    }
}
