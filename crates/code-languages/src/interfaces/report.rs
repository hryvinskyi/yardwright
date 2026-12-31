//! What is told of a document while it is read.

use std::collections::BTreeMap;
use std::ops::Range;

use yw_code_model::facts::MOST_NAME_BYTES;
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::interfaces::{InterfaceFact, Protocol, Side};
use yw_code_model::names::RelativePath;

use super::contents::{Contents, Description};
use super::document::{Document, Loose, REFERENCE, is_inside};
use super::tree::{Entry, Node, NodeId, Tree};
use super::{Described, InterfaceReport};

/// The most operations that are told of one document.
const MOST_OPERATIONS: usize = 5000;

/// The longest route or channel, in bytes.
const MOST_ROUTE_BYTES: usize = 512;

/// How many things that are not known are told one by one. The others are told by their number.
const MOST_GAPS: usize = 20;

/// The key by which a table of YAML takes over what another one holds.
const MERGE: &str = "<<";

/// Reads the operations of a parsed document.
pub(super) type Read = fn(&mut Report<'_, '_>);

/// The operations and the gaps of a document that were found so far.
pub(super) struct Report<'d, 'f> {
    document: &'d Document<'f>,
    contents: Contents<'d, 'f>,
    title: String,
    version: Option<String>,
    operations: Vec<Described>,
    left_operations: usize,
    gaps: Vec<Gap>,
    left_gaps: usize,
    /// Whether an operation may stand where something could not be read.
    has_more: bool,
}

/// An operation that was found.
pub(super) struct Found<'p> {
    pub side: Side,
    pub protocol: Protocol,
    /// The name that the document gives the operation.
    pub name: Option<&'p str>,
    /// What it is told by.
    pub operation: String,
    pub method: Option<String>,
    pub route: &'p str,
    pub at: &'p Range<usize>,
    pub description: Description<'p>,
}

/// Reads a document.
pub(super) fn report(path: &RelativePath, bytes: &[u8], read: Read) -> InterfaceReport {
    let document = match Document::read(path, bytes) {
        Ok(document) => document,
        Err(gap) => {
            return InterfaceReport {
                operations: Vec::new(),
                gaps: vec![gap],
                has_more: true,
            };
        }
    };
    let mut report = Report::of(&document);
    report.look_around();
    read(&mut report);
    report.finish()
}

impl<'d, 'f> Report<'d, 'f> {
    fn of(document: &'d Document<'f>) -> Self {
        Self {
            document,
            contents: Contents::of(document),
            title: String::new(),
            version: None,
            operations: Vec::new(),
            left_operations: 0,
            gaps: Vec::new(),
            left_gaps: 0,
            has_more: false,
        }
    }

    pub(super) const fn tree(&self) -> &'d Tree<'f> {
        self.document.tree()
    }

    /// Whether the document says by a key that it is of one of these versions of its format. `told` is
    /// how a person calls them.
    pub(super) fn is_of(&mut self, key: &str, versions: &[&str], told: &str) -> bool {
        let tree = self.tree();
        let stated = tree.text_of(tree.root(), key).unwrap_or_default();
        let is_known = versions.iter().any(|known| stated.starts_with(known));
        if !is_known {
            let at = tree.get(tree.root(), key).map(|entry| &entry.at);
            let detail = format!("the document does not say that it is of {told}");
            self.lose(GapReason::VersionUnknown, at, &detail);
        }
        is_known
    }

    /// Reads the title and the version that the document gives itself.
    pub(super) fn introduce(&mut self) {
        self.title = self.introduced("title").unwrap_or_default();
        self.version = self.introduced("version");
        if self.version.is_none() {
            let detail = "the document gives itself no version that can be told";
            self.gap(GapReason::VersionUnknown, None, detail);
        }
    }

    fn introduced(&mut self, key: &str) -> Option<String> {
        let tree = self.tree();
        let info = tree.get(tree.root(), "info")?;
        let text = tree.text_of(info.value, key)?.trim();
        if text.len() > MOST_NAME_BYTES {
            let detail = format!("the {key} of the document has more than {MOST_NAME_BYTES} bytes");
            self.gap(GapReason::TooManyFacts, Some(&info.at), &detail);
            return None;
        }
        Some(text.to_owned())
    }

    /// The entries of a table that a part holds. None there is no gap, and something else is one.
    pub(super) fn entries(
        &mut self,
        node: NodeId,
        key: &str,
    ) -> impl Iterator<Item = (&'d str, &'d Entry)> + use<'d, 'f> {
        let tree = self.tree();
        let held = tree.get(node, key);
        let table = held.and_then(|entry| tree.table(entry.value));
        if let Some(entry) = held
            && table.is_none()
        {
            let detail = format!("{key} is no table");
            self.lose(GapReason::GrammarError, Some(&entry.at), &detail);
        }
        self.look_for_a_merge(held.map_or(node, |entry| entry.value));
        let entries = table.into_iter().flatten();
        let entries = entries.map(|(name, entry)| (name.as_ref(), entry));
        entries.filter(|(name, _)| *name != MERGE)
    }

    /// Notes that a table in which operations are looked for may take over some that are not read.
    /// The merge itself is told already.
    pub(super) fn look_for_a_merge(&mut self, node: NodeId) {
        self.has_more |= self.tree().get(node, MERGE).is_some();
    }

    /// The part that another one stands for, with the name that it has there; none when nobody can
    /// tell which one that is, so that what it describes is lost. `at` is the place that is told of
    /// it then.
    pub(super) fn followed(
        &mut self,
        node: NodeId,
        at: &Range<usize>,
    ) -> Option<(NodeId, Option<&'d str>)> {
        let document = self.document;
        match document.follow(node) {
            Ok(found) => Some((found.node, found.name)),
            // Every reference that leads out is told already.
            Err(Loose::Outside) => {
                self.has_more = true;
                None
            }
            Err(Loose::Nowhere(target)) => {
                let detail = format!("{target} leads to nothing in the document");
                self.lose(GapReason::UnresolvedName, Some(at), &detail);
                None
            }
        }
    }

    /// Tells what could not be read where operations would stand.
    pub(super) fn lose(&mut self, reason: GapReason, at: Option<&Range<usize>>, detail: &str) {
        self.has_more = true;
        self.gap(reason, at, detail);
    }

    /// Tells what is not known and hides no operation.
    fn gap(&mut self, reason: GapReason, at: Option<&Range<usize>>, detail: &str) {
        if self.gaps.len() < MOST_GAPS {
            self.gaps.push(self.document.gap(reason, at, detail));
        } else {
            self.left_gaps += 1;
        }
    }

    /// Adds an operation, unless a name in it is longer than what is kept.
    pub(super) fn add(&mut self, found: &Found<'_>) {
        if self.operations.len() == MOST_OPERATIONS {
            self.left_operations += 1;
            self.has_more = true;
            return;
        }
        let name = found.name.unwrap_or_default();
        let method = found.method.as_deref().unwrap_or_default();
        // An operation without a name is told by its method and its route.
        let is_long = found.route.len() > MOST_ROUTE_BYTES
            || [name, method].iter().any(|own| own.len() > MOST_NAME_BYTES)
            || found.operation.len() > MOST_NAME_BYTES + 1 + MOST_ROUTE_BYTES;
        if is_long {
            let detail = "the name or the route of an operation is too long to be kept";
            self.lose(GapReason::TooManyFacts, Some(found.at), detail);
            return;
        }
        self.operations.push(Described {
            name: found.name.map(str::to_owned),
            fact: InterfaceFact {
                side: found.side,
                protocol: found.protocol,
                document: self.document.path().clone(),
                title: self.title.clone(),
                version: self.version.clone(),
                operation: found.operation.clone(),
                method: found.method.clone(),
                route: Some(found.route.to_owned()),
                handler: None,
                content: self.contents.digest(found.description),
                site: self.document.site(found.at),
            },
        });
    }

    /// Tells what stands in the document and is not followed, wherever it is.
    fn look_around(&mut self) {
        let tree = self.tree();
        let mut outside: BTreeMap<&str, &Range<usize>> = BTreeMap::new();
        let mut merges = Vec::new();
        for node in tree.nodes() {
            let Node::Table(table) = node else { continue };
            if let Some(entry) = table.get(REFERENCE)
                && let Some(target) = tree.text(entry.value)
                && !is_inside(target)
            {
                let file = target.split('#').next().unwrap_or_default();
                let first = outside.entry(file).or_insert(&entry.at);
                if entry.at.start < first.start {
                    *first = &entry.at;
                }
            }
            merges.extend(table.get(MERGE).map(|entry| &entry.at));
        }
        let mut outside: Vec<_> = outside.into_iter().collect();
        outside.sort_by_key(|(_, at)| at.start);
        merges.sort_by_key(|at| at.start);
        for (file, at) in outside {
            let detail = format!("{file} is not opened, and what it describes is not known");
            self.gap(GapReason::UnresolvedName, Some(at), &detail);
        }
        for at in merges {
            let detail = "what a table takes over by a merge is not read";
            self.gap(GapReason::NotStated, Some(at), detail);
        }
    }

    fn finish(self) -> InterfaceReport {
        let mut gaps = self.gaps;
        let mut tell = |detail: &str| {
            let gap = self.document.gap(GapReason::TooManyFacts, None, detail);
            gaps.push(gap);
        };
        match self.left_operations {
            0 => {}
            1 => tell(&format!(
                "1 operation behind the first {MOST_OPERATIONS} is not kept"
            )),
            several => tell(&format!(
                "{several} operations behind the first {MOST_OPERATIONS} are not kept"
            )),
        }
        if self.contents.is_cut() {
            tell("a change of the document counts as one of each operation in it");
        }
        match self.left_gaps {
            0 => {}
            1 => tell("1 more thing is not known"),
            several => tell(&format!("{several} more things are not known")),
        }
        InterfaceReport {
            operations: self.operations,
            gaps,
            has_more: self.has_more,
        }
    }
}
