//! A small resolver over a graph. Each question asks for one kind of thing and names just that as what
//! it used, so that nothing else can drop its answer.

use std::collections::{BTreeMap, BTreeSet};

use yw_code_model::evidence::{Confidence, Evidence};
use yw_code_model::facts::{FileModule, ModuleRef, NamePath, Reference, Target};
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::names::RelativePath;
use yw_code_model::reader::{
    BindingSource, BindingTarget, DeclarationRow, FileId, GraphReader, ModuleDigest, OutsideTarget,
    ReferenceId, Resolution, ResolvedTarget, SourceFile, SymbolAddressDigest, SymbolId, Used,
};
use yw_code_model::terms::TermKind;
use yw_code_store::Reader;

/// What the references of the test ask for.
pub const QUESTIONS: [&str; 8] = [
    "name",
    "module",
    "member",
    "subtypes",
    "implementations",
    "file",
    "packages",
    "bindings",
];

/// A resolution in which files are named by their paths.
pub type Answer = (
    Vec<(RelativePath, u32, Confidence, Vec<Evidence>)>,
    Vec<OutsideTarget>,
    Vec<Gap>,
    BTreeSet<Used>,
);

pub struct Resolver<'a> {
    reader: &'a Reader,
    paths: BTreeMap<FileId, RelativePath>,
}

pub fn question(reference: &Reference) -> &'static str {
    match &reference.target {
        Target::Member { .. } => "member",
        Target::Path(path) => match path.written.split_once(' ') {
            Some(("subtypes", _)) => "subtypes",
            Some(("implementations", _)) => "implementations",
            Some(("file", _)) => "file",
            None if path.written == "packages" => "packages",
            None if path.written == "bindings" => "bindings",
            _ if path.candidates.is_empty() => "name",
            _ => "module",
        },
        Target::Dynamic => "nothing",
    }
}

/// What is found on the way to an answer.
#[derive(Default)]
struct Found {
    targets: Vec<SymbolId>,
    /// Who says that a target is one.
    evidence: BTreeMap<SymbolId, Vec<Evidence>>,
    outside: Vec<OutsideTarget>,
    notes: Vec<Gap>,
    used: BTreeSet<Used>,
}

impl Found {
    /// Says something of a file in the answer without naming a target in it.
    fn note(&mut self, file: &SourceFile, told: String) {
        self.notes.push(Gap {
            path: Some(file.path.clone()),
            detail: Some(format!("{told} under {:?}", file.conditions)),
            ..Gap::new(GapReason::Other)
        });
    }

    fn missing(&mut self, what: &str) {
        self.notes.push(Gap {
            detail: Some(what.to_owned()),
            ..Gap::new(GapReason::UnresolvedName)
        });
    }
}

impl<'a> Resolver<'a> {
    pub fn new(reader: &'a Reader) -> Self {
        let rows = reader.files(None, usize::MAX).unwrap().rows;
        let paths = rows
            .iter()
            .map(|row| (row.file.id, row.file.path.clone()))
            .collect();
        Self { reader, paths }
    }

    pub fn answer(&self, resolution: &Resolution) -> Answer {
        let targets = resolution
            .targets
            .iter()
            .map(|target| {
                let path = self.paths[&target.symbol.file].clone();
                let evidence = target.evidence.clone();
                (path, target.symbol.local.0, target.confidence, evidence)
            })
            .collect();
        (
            targets,
            resolution.outside.clone(),
            resolution.gaps.clone(),
            resolution.used.clone(),
        )
    }

    pub fn resolve(&self, id: ReferenceId, reference: &Reference) -> Resolution {
        let mut found = Found::default();
        match &reference.target {
            Target::Dynamic => {}
            Target::Member { receiver, name } => {
                let TermKind::Named { path, .. } = &receiver.kind else {
                    panic!("a receiver is a named type here")
                };
                self.member(&path.written, name, &mut found, &mut BTreeSet::new());
            }
            Target::Path(path) => match question(reference) {
                "subtypes" => self.subtypes(&reference.name, &mut found),
                "implementations" => self.implementations(&reference.name, &mut found),
                "file" => self.file(&reference.name, &mut found),
                "packages" => self.packages(&mut found),
                "bindings" => self.bindings(id, &mut found),
                "name" => self.name(&reference.name, &mut found),
                _ => self.module(path, &mut found),
            },
        }
        let confidence = match found.targets.len() {
            1 => Confidence::Proven,
            _ => Confidence::Possible,
        };
        let target = |symbol| ResolvedTarget {
            symbol,
            confidence,
            evidence: found.evidence.get(&symbol).cloned().unwrap_or_default(),
        };
        Resolution {
            reference: id,
            targets: found.targets.into_iter().map(target).collect(),
            outside: found.outside,
            gaps: found.notes,
            used: found.used,
        }
    }

    /// The first two declarations of a name, and the imports that give it another one.
    fn name(&self, name: &str, found: &mut Found) {
        found.used.insert(Used::Name(name.to_owned()));
        let page = self.reader.declarations_named(name, 2).unwrap();
        if page.more {
            found.missing("a page was cut");
        }
        found
            .targets
            .extend(page.rows.iter().map(DeclarationRow::id));
        for row in page.rows {
            found.note(&row.file, row.qualified);
        }
        for row in self.reader.aliases_of(name).unwrap() {
            found.note(
                &row.file,
                format!("alias {:?} at {:?}", row.import.name, row.import.site),
            );
        }
    }

    /// A name in a module, through what the module passes on. The files are read by their module only.
    fn module(&self, path: &NamePath, found: &mut Found) {
        let candidate = &path.candidates[0];
        let mut waiting = vec![candidate.module.clone()];
        let mut seen = BTreeSet::new();
        while let Some(module) = waiting.pop() {
            let module = match module {
                ModuleRef::Tree(segments) => FileModule::Tree(segments),
                ModuleRef::Absolute(segments) => FileModule::Named(segments),
                _ => continue,
            };
            if !seen.insert(module.clone()) {
                continue;
            }
            found.used.insert(Used::Module(ModuleDigest::of(&module)));
            let files = self.reader.files_of(&module).unwrap();
            if files.is_empty() {
                found.missing("no such module");
            }
            for file in files {
                let facts = self.reader.facts(file.file.id).unwrap().unwrap();
                found.note(
                    &file.file,
                    format!("{} declarations", facts.declarations.len()),
                );
                for declaration in &facts.declarations {
                    if declaration.container.is_none() && declaration.name == candidate.name {
                        let file = file.file.id;
                        found.targets.push(SymbolId {
                            file,
                            local: declaration.id,
                        });
                    }
                }
                let passed = facts.imports.iter().filter(|import| {
                    import.exported
                        && (import.everything || import.name.as_ref() == Some(&candidate.name))
                });
                waiting.extend(passed.map(|import| import.path.candidates[0].module.clone()));
            }
        }
    }

    /// A member of a type, of its implementations or of what it stands under.
    fn member(&self, owner: &str, name: &str, found: &mut Found, seen: &mut BTreeSet<String>) {
        if !seen.insert(owner.to_owned()) {
            return;
        }
        found.used.insert(Used::Name(owner.to_owned()));
        let types = self.reader.declarations_named(owner, 9).unwrap().rows;
        let mut supertypes = Vec::new();
        for holder in types {
            let address = SymbolAddressDigest::of(&holder.file.path, &holder.qualified);
            found.used.insert(Used::Members(address));
            let members = self.reader.members(holder.id()).unwrap();
            found.note(&holder.file, format!("{} members", members.len()));
            let named = members
                .iter()
                .filter(|member| member.declaration.name == name);
            found.targets.extend(named.map(DeclarationRow::id));
            let above = &holder.declaration.supertypes;
            supertypes.extend(above.iter().map(|above| above.path.written.clone()));
        }
        for above in supertypes {
            self.member(&above, name, found, seen);
        }
    }

    fn subtypes(&self, name: &str, found: &mut Found) {
        found.used.insert(Used::Subtypes(name.to_owned()));
        for row in self.reader.subtypes_of(name).unwrap() {
            found.note(
                &row.file,
                format!("{} at {:?}", row.qualified, row.declaration.site),
            );
        }
        for row in self.reader.implementations_of(name).unwrap() {
            if row
                .declaration
                .contract
                .is_some_and(|contract| contract.may_lead_to(name))
            {
                found.note(&row.file, row.qualified);
            }
        }
    }

    fn implementations(&self, name: &str, found: &mut Found) {
        found.used.insert(Used::Name(name.to_owned()));
        for row in self.reader.implementations_of(name).unwrap() {
            found.note(
                &row.file,
                format!("{} at {:?}", row.qualified, row.declaration.site),
            );
        }
    }

    fn file(&self, path: &str, found: &mut Found) {
        let path = RelativePath::parse(path).unwrap();
        match self.reader.file(&path).unwrap() {
            Some(row) => found.note(&row.file, row.facts.to_string()),
            None => found.missing("no such file"),
        }
        found.used.insert(Used::File(path));
    }

    fn packages(&self, found: &mut Found) {
        found.used.insert(Used::Packages);
        for package in &*self.reader.packages().unwrap() {
            found.missing(&format!("{} {:?}", package.name, package.version));
        }
    }

    fn bindings(&self, id: ReferenceId, found: &mut Found) {
        found
            .used
            .insert(Used::Bindings(self.paths[&id.file].clone()));
        let mut heard = BTreeSet::new();
        for binding in self.reader.bindings_from(id).unwrap() {
            // Builds that share one index are one witness.
            let witness = match &binding.source {
                BindingSource::Build { artifact, .. } => artifact.to_string(),
                BindingSource::Adapter { program, .. } => program.id().to_string(),
            };
            if !heard.insert((witness, binding.target.clone())) {
                continue;
            }
            match &binding.target {
                BindingTarget::Outside(target) => found.outside.push(target.clone()),
                BindingTarget::Here(target) => {
                    let evidence = found.evidence.entry(*target).or_default();
                    evidence.push(binding.evidence());
                    if evidence.len() == 1 {
                        found.targets.push(*target);
                    }
                }
            }
        }
    }
}
