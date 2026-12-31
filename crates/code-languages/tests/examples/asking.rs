//! Asks the engine what the marks of an example say.

use std::collections::{BTreeMap, BTreeSet};

use yw_code_engine::Engine;
use yw_code_languages::{Languages, ManifestFiles};
use yw_code_model::evidence::{Confidence, Relation as Told};
use yw_code_model::facts::{DeclarationKind, ReferenceRole};
use yw_code_model::fakes::MemoryGraph;
use yw_code_model::gaps::{Gap, StopReason};
use yw_code_model::names::RelativePath;
use yw_code_model::reader::{
    Budget, DeclarationRow, GapScope, GraphReader, ReferenceRow, Resolution,
};

use crate::reading::{Asked, Example, Expected, Mark, Named, Relation};

/// More than any example has of anything.
const ALL: usize = 1000;

struct Unlimited;

impl Budget for Unlimited {
    fn stop(&self) -> Option<StopReason> {
        None
    }
}

/// The repository of an example.
pub struct Repository {
    graph: MemoryGraph,
    unread: BTreeSet<String>,
}

/// The place of a mark.
type Place<'a> = (&'a str, u32);

/// A declaration by its file and its qualified name.
type Address = (String, String);

/// A use by its file and the byte it starts at.
type Used = (Relation, String, u32);

impl Repository {
    pub fn of(example: &Example) -> Self {
        let languages = Languages::standard();
        let mut manifests = ManifestFiles::new(example.files.iter().map(|file| path(&file.path)));
        let mut unread = BTreeSet::new();
        let mut facts = Vec::new();
        for file in &example.files {
            let at = path(&file.path);
            let is_manifest = languages
                .manifests()
                .any(|reader| reader.reads(at.file_name()));
            if is_manifest {
                manifests.add(at.clone(), file.text.clone().into_bytes());
            }
            if let Some(adapter) = languages.of(&at) {
                let read = adapter
                    .extract(&at, file.text.as_bytes(), &Unlimited)
                    .unwrap();
                read.check().unwrap();
                facts.push((at, read));
            } else if !is_manifest {
                unread.insert(file.path.clone());
            }
        }
        let mut packages = Vec::new();
        let mut gaps = Vec::new();
        for reader in languages.manifests() {
            let report = reader.packages(&manifests);
            packages.extend(report.packages);
            gaps.extend(report.gaps);
        }
        let graph = MemoryGraph::of(facts)
            .unwrap()
            .with_packages(packages)
            .with_gaps(gaps);
        Self { graph, unread }
    }

    /// What the engine answers otherwise than the example says.
    pub fn failures(&self, example: &Example) -> Vec<String> {
        let mut places: BTreeMap<Place<'_>, Vec<&Mark>> = BTreeMap::new();
        for mark in &example.marks {
            places
                .entry((&mark.path, mark.offset))
                .or_default()
                .push(mark);
        }
        let mut failures = Vec::new();
        for (place, marks) in &places {
            failures.extend(self.at_place(*place, marks));
        }
        failures.extend(self.uses_of_marked(&example.marks));
        failures.extend(
            example
                .answers
                .iter()
                .filter_map(|asked| self.answer(asked).err()),
        );
        failures
    }

    fn engine(&self) -> Engine<'_, MemoryGraph> {
        Engine::new(&self.graph, &Unlimited)
    }

    fn at_place(&self, (file, offset): Place<'_>, marks: &[&Mark]) -> Vec<String> {
        let at = path(file);
        let resolved = self
            .graph
            .reference_at(&at, offset)
            .unwrap()
            .map(|row| (self.engine().target_of(row.id()).unwrap(), row));
        let led = resolved
            .as_ref()
            .map(|(resolution, row)| self.leads(resolution, row))
            .unwrap_or_default();
        let mut expected = BTreeSet::new();
        let mut failures = Vec::new();
        for mark in marks {
            let said = format!("{file}:{} {:?}", mark.line, mark.written);
            match &mark.expected {
                Expected::Leads(relation, named) => {
                    expected.insert((*relation, self.the_only(named)));
                }
                Expected::Gap(reason) => {
                    let found = self.gaps_at(&at, offset, resolved.as_ref());
                    if !found.contains(reason) {
                        failures.push(format!("{said}: the gaps are {found:?}"));
                    }
                }
                Expected::Types(names) => {
                    let answer = self.engine().type_at(&at, offset).unwrap();
                    let types: BTreeSet<&str> = answer
                        .result
                        .variants
                        .iter()
                        .map(|variant| variant.name.as_str())
                        .collect();
                    let names: BTreeSet<&str> = names.iter().map(String::as_str).collect();
                    if types != names {
                        failures.push(format!(
                            "{said}: the types are {types:?}, gaps {:?}",
                            reasons(answer.gaps())
                        ));
                    }
                }
                Expected::Nowhere => {
                    if !led.is_empty() {
                        failures.push(format!("{said}: it leads to {}", told(&led)));
                    }
                }
            }
        }
        if !expected.is_empty() && led != expected {
            let gaps = resolved
                .as_ref()
                .map(|(resolution, _)| reasons(&resolution.gaps));
            failures.push(format!(
                "{file}:{} {:?}: it leads to {}, gaps {gaps:?}",
                marks[0].line,
                marks[0].written,
                told(&led),
            ));
        }
        failures
    }

    fn leads(&self, resolution: &Resolution, row: &ReferenceRow) -> BTreeSet<(Relation, Address)> {
        resolution
            .targets
            .iter()
            .map(|target| {
                let declared = self.graph.declaration(target.symbol).unwrap().unwrap();
                let relation = match (row.reference.role, target.confidence) {
                    (ReferenceRole::Call, Confidence::Proven) => Relation::Calls,
                    (ReferenceRole::Call, _) => Relation::MayCall,
                    _ => Relation::References,
                };
                (relation, self.address(&declared))
            })
            .collect()
    }

    /// The reasons of the gaps that the place leaves: of its reference, and of the file there.
    fn gaps_at(
        &self,
        at: &RelativePath,
        offset: u32,
        resolved: Option<&(Resolution, ReferenceRow)>,
    ) -> BTreeSet<String> {
        let of_file = self.graph.gaps(GapScope::File(at.clone()), ALL).unwrap();
        let there: Vec<Gap> = of_file
            .into_iter()
            .filter(|gap| {
                gap.site
                    .is_some_and(|site| site.span.start <= offset && offset < site.span.end)
            })
            .chain(
                resolved
                    .map(|(resolution, _)| resolution.gaps.clone())
                    .unwrap_or_default(),
            )
            .collect();
        reasons(&there)
    }

    /// Every use of a declaration that a mark names has a mark, but for those of types, which are
    /// checked where they are marked.
    fn uses_of_marked(&self, marks: &[Mark]) -> Vec<String> {
        let mut marked: BTreeMap<Address, BTreeSet<Used>> = BTreeMap::new();
        for mark in marks {
            if let Expected::Leads(relation, named) = &mark.expected {
                marked.entry(self.the_only(named)).or_default().insert((
                    *relation,
                    mark.path.clone(),
                    mark.offset,
                ));
            }
        }
        let mut failures = Vec::new();
        for (target, marked) in marked {
            for declared in self.declared(&target) {
                if is_type(declared.declaration.kind) {
                    continue;
                }
                let used = self.uses(&declared);
                for (relation, file, offset) in used.difference(&marked) {
                    failures.push(format!(
                        "{}#{}: {relation:?} at {file}, byte {offset}, is not marked",
                        target.0, target.1
                    ));
                }
                for (relation, file, offset) in marked.difference(&used) {
                    failures.push(format!(
                        "{}#{}: {relation:?} at {file}, byte {offset}, is not among its uses",
                        target.0, target.1
                    ));
                }
            }
        }
        failures
    }

    fn uses(&self, declared: &DeclarationRow) -> BTreeSet<Used> {
        let mut used = BTreeSet::new();
        let mut after = None;
        loop {
            let part = self.engine().uses_of(declared.id(), after, ALL).unwrap();
            for one in part.proven.iter().chain(&part.possible) {
                let relation = match one.relation {
                    Told::Calls => Relation::Calls,
                    Told::MayCall => Relation::MayCall,
                    Told::Defines
                    | Told::References
                    | Told::Implements
                    | Told::DependsOn
                    | Told::TestedBy
                    | Told::Other => Relation::References,
                };
                let file = one.reference.file.path.as_str().to_owned();
                used.insert((relation, file, one.reference.reference.site.span.start));
            }
            after = part.next;
            if after.is_none() {
                return used;
            }
        }
    }

    fn answer(&self, asked: &Asked) -> Result<(), String> {
        match asked {
            Asked::Unknown(extension) => {
                let ending = format!(".{extension}");
                if self.unread.iter().any(|file| file.ends_with(&ending)) {
                    Ok(())
                } else {
                    Err(format!("a language reads {ending}"))
                }
            }
            Asked::Implementations(of, expected) => {
                let mut found = BTreeSet::new();
                for contract in self.declared(&self.the_only(of)) {
                    let all = self.engine().implementations_of(contract.id()).unwrap();
                    found.extend(
                        all.iter()
                            .map(|one| (one.test, self.address(&one.declaration))),
                    );
                }
                let expected: BTreeSet<_> = expected
                    .iter()
                    .map(|(test, named)| (*test, self.the_only(named)))
                    .collect();
                same(
                    &format!("implementations of {}", of.qualified),
                    &found,
                    &expected,
                )
            }
            Asked::Ambiguous(name, expected) => {
                let answer = self.engine().declarations_named(name).unwrap();
                let found: BTreeSet<_> = answer
                    .result
                    .roots
                    .iter()
                    .map(|root| {
                        let address = &root.address;
                        (address.path.as_str().to_owned(), address.qualified.clone())
                    })
                    .collect();
                let expected = expected.iter().map(|named| self.the_only(named)).collect();
                same(&format!("declarations of {name}"), &found, &expected)
            }
        }
    }

    /// The address that a mark names, which has to be there. A mark may write `()` for a function
    /// that shares its name with no field.
    fn the_only(&self, named: &Named) -> Address {
        let plain = (named.path.clone(), named.qualified.clone());
        let called = (named.path.clone(), format!("{}()", named.qualified));
        let functions = self.declared(&plain).iter().all(is_function);
        let address = if named.callable && (!functions || !self.declared(&called).is_empty()) {
            called
        } else {
            plain
        };
        let (file, qualified) = &address;
        assert!(
            !self.declared(&address).is_empty(),
            "{file}#{qualified} is not declared"
        );
        address
    }

    /// The declarations of an address. There are several where only a condition tells them apart.
    fn declared(&self, address: &Address) -> Vec<DeclarationRow> {
        let name = address.1.rsplit("::").next().unwrap_or(&address.1);
        let named = self
            .graph
            .declarations_named(name.trim_end_matches("()"), ALL);
        let mut rows = named.unwrap().rows;
        rows.retain(|row| self.address(row) == *address);
        rows
    }

    /// The address of a declaration. That of a function ends with `()` where a field has the same
    /// name.
    fn address(&self, row: &DeclarationRow) -> Address {
        let same_name = self
            .graph
            .declarations_named(&row.declaration.name, ALL)
            .unwrap();
        let is_shared = is_function(row)
            && same_name.rows.iter().any(|other| {
                other.file.path == row.file.path
                    && other.qualified == row.qualified
                    && !is_function(other)
            });
        let call = if is_shared { "()" } else { "" };
        let file = row.file.path.as_str().to_owned();
        (file, format!("{}{call}", row.qualified))
    }
}

fn is_function(row: &DeclarationRow) -> bool {
    matches!(
        row.declaration.kind,
        DeclarationKind::Function | DeclarationKind::Method
    )
}

/// Whether only the marked uses of such a declaration are looked at.
fn is_type(kind: DeclarationKind) -> bool {
    !matches!(
        kind,
        DeclarationKind::Function
            | DeclarationKind::Method
            | DeclarationKind::Field
            | DeclarationKind::Constant
    )
}

fn path(text: &str) -> RelativePath {
    RelativePath::parse(text).unwrap()
}

/// The reasons as the marks write them.
fn reasons(gaps: &[Gap]) -> BTreeSet<String> {
    gaps.iter()
        .map(|gap| {
            let word = serde_json::to_value(gap.reason).unwrap();
            word.as_str().unwrap().to_owned()
        })
        .collect()
}

fn told(led: &BTreeSet<(Relation, Address)>) -> String {
    if led.is_empty() {
        return "nothing".to_owned();
    }
    let all: Vec<String> = led
        .iter()
        .map(|(relation, (file, qualified))| format!("{relation:?} {file}#{qualified}"))
        .collect();
    all.join(" and ")
}

fn same<T: std::fmt::Debug + Ord>(
    what: &str,
    found: &BTreeSet<T>,
    expected: &BTreeSet<T>,
) -> Result<(), String> {
    if found == expected {
        return Ok(());
    }
    Err(format!("{what}: found {found:?}, expected {expected:?}"))
}
