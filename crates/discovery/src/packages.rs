//! The packages of a project, and which of them belong to another.

use std::collections::{BTreeMap, BTreeSet};

use globset::{GlobBuilder, GlobSet, GlobSetBuilder};

use crate::ecosystem::{self, Ecosystem, Meant, Package, Place, Used};
use crate::look::Opened;
use crate::tree::{Tree, around, depth, is_passed_over, led_to, parted};
use crate::workflows::{Step, Steps};

/// The most patterns of folders that a package is heard on.
const MOST_PATTERNS: usize = 2000;

/// The longest of them, in bytes.
const LONGEST_PATTERN: usize = 500;

/// A package that belongs to no other.
pub(crate) struct Root {
    pub(crate) folder: String,
    /// Which of the kinds it is.
    pub(crate) kind: usize,
    pub(crate) manifest: String,
    /// `None` when its manifest could not be read.
    pub(crate) package: Option<Package>,
    /// How many packages belong to it.
    pub(crate) packages: usize,
}

/// Where a package lies that belongs to another.
struct Lying {
    manifest: String,
    /// The folder of the other.
    owner: String,
}

/// A package that belongs to another.
pub(crate) struct Member<'a> {
    pub(crate) package: Package,
    pub(crate) owner: &'a Root,
}

/// All packages.
pub(crate) struct Packages {
    pub(crate) kinds: Vec<Box<dyn Ecosystem>>,
    pub(crate) roots: Vec<Root>,
    /// Those that belong to another, by their kinds and folders.
    members: BTreeMap<(usize, String), Lying>,
    /// What workflows start for the packages, by the kinds and folders of these.
    used: BTreeMap<(usize, String), Vec<Used>>,
    /// How many lie in folders that are passed over.
    pub(crate) passed_over: usize,
}

impl Packages {
    pub(crate) fn of(tree: &Tree, opened: &Opened<'_>, workflows: &[(&str, Steps)]) -> Self {
        let kinds = ecosystem::all();
        let steps = workflows.iter().flat_map(|(_, steps)| &steps.plain);
        let mut packages = Self {
            used: used(&kinds, steps),
            kinds,
            roots: Vec::new(),
            members: BTreeMap::new(),
            passed_over: 0,
        };
        for kind in 0..packages.kinds.len() {
            packages.add(kind, tree, opened);
        }
        packages
            .roots
            .sort_by_key(|root| (depth(&root.folder), root.folder.clone(), root.kind));
        packages
    }

    fn add(&mut self, kind: usize, tree: &Tree, opened: &Opened<'_>) {
        let (manifests, passed_over) = manifests(&*self.kinds[kind], tree);
        self.passed_over += passed_over;
        // Those nearest to the top say what belongs to them before the others are read.
        let mut folders: Vec<_> = manifests.into_iter().collect();
        folders.sort_by_key(|(folder, _)| depth(folder));
        let mut roots: BTreeMap<String, (Root, Belonging)> = BTreeMap::new();
        for (folder, manifest) in folders {
            let has = |above: &&str| {
                let belonging = roots.get(*above).map(|(_, belonging)| belonging);
                belonging.is_some_and(|belonging| belonging.has(below(above, &folder)))
            };
            let owner = around(&folder).find(has).map(str::to_owned);
            if let Some((owner, _)) = owner.and_then(|owner| roots.get_mut(&owner)) {
                owner.packages += 1;
                let owner = owner.folder.clone();
                self.members
                    .insert((kind, folder), Lying { manifest, owner });
                continue;
            }
            let place = Place {
                folder: &folder,
                manifest: &manifest,
                tree,
                opened,
                used: self.used_for(kind, &folder),
            };
            let package = self.read(kind, &place);
            let belonging = package.as_ref().map(Belonging::of).unwrap_or_default();
            let root = Root {
                folder: folder.clone(),
                kind,
                manifest,
                package,
                packages: 0,
            };
            roots.insert(folder, (root, belonging));
        }
        self.roots.extend(roots.into_values().map(|(root, _)| root));
    }

    fn read(&self, kind: usize, place: &Place<'_>) -> Option<Package> {
        let package = self.kinds[kind].package(place);
        package.map_err(|why| place.tell(place.manifest, why)).ok()
    }

    fn used_for(&self, kind: usize, folder: &str) -> &[Used] {
        let used = self.used.get(&(kind, folder.to_owned()));
        used.map(Vec::as_slice).unwrap_or_default()
    }

    /// The package of the `kind` that belongs to no other and lies in the `folder`.
    pub(crate) fn root(&self, kind: usize, folder: &str) -> Option<&Root> {
        let mut roots = self.roots.iter();
        roots.find(|root| root.kind == kind && root.folder == folder)
    }

    /// The package of the `kind` that belongs to another and lies in the `folder`. One that does not say
    /// itself which program is its own has that of the other.
    pub(crate) fn member(
        &self,
        kind: usize,
        folder: &str,
        tree: &Tree,
        opened: &Opened<'_>,
    ) -> Option<Member<'_>> {
        let lying = self.members.get(&(kind, folder.to_owned()))?;
        let owner = self.root(kind, &lying.owner)?;
        let decided = owner.package.as_ref().filter(|owner| !owner.is_undecided);
        let mut package = self.read(
            kind,
            &Place {
                folder,
                manifest: &lying.manifest,
                tree,
                opened,
                used: match decided {
                    Some(_) => &[],
                    None => self.used_for(kind, folder),
                },
            },
        )?;
        if let Some(decided) = decided.filter(|_| package.is_undecided) {
            package.runners.clone_from(&decided.runners);
        }
        Some(Member { package, owner })
    }

    /// Whether `folder` is that of a package which belongs to another, or lies in one.
    pub(crate) fn is_in_a_member(&self, folder: &str) -> bool {
        let is_one = |folder: &str| {
            (0..self.kinds.len()).any(|kind| self.members.contains_key(&(kind, folder.to_owned())))
        };
        is_one(folder) || around(folder).any(is_one)
    }
}

/// What the `steps` start for packages of the `kinds`, by the kinds and folders of these.
fn used<'s>(
    kinds: &[Box<dyn Ecosystem>],
    steps: impl Iterator<Item = &'s Step>,
) -> BTreeMap<(usize, String), Vec<Used>> {
    let mut all: BTreeMap<_, Vec<Used>> = BTreeMap::new();
    for step in steps {
        let words = step.words();
        let mut meant = kinds.iter().map(|kind| kind.meant(&words)).enumerate();
        let Some((kind, meant)) = meant.find_map(|(at, meant)| Some((at, meant?))) else {
            continue;
        };
        let script = match &meant {
            Meant::Ready { .. } => None,
            Meant::Script { name, .. } => Some((*name).to_owned()),
            Meant::Judged { .. } => continue,
        };
        if let (Some(folder), Some(program)) = (led_to(&step.folder, meant.folder()), words.first())
        {
            let program = (*program).to_owned();
            let used = all.entry((kind, folder)).or_default();
            used.push(Used { program, script });
        }
    }
    all
}

/// The manifests of a kind, by their folders, and how many folders with one are passed over.
fn manifests(kind: &dyn Ecosystem, tree: &Tree) -> (BTreeMap<String, String>, usize) {
    let mut found: BTreeMap<&str, (usize, &str)> = BTreeMap::new();
    let mut passed_over = BTreeSet::new();
    for name in tree.names() {
        let (folder, file) = parted(name);
        let is_called = |pattern: &&str| match pattern.strip_prefix('*') {
            Some(end) => file.ends_with(end),
            None => file == *pattern,
        };
        let Some(place) = kind.manifests().iter().position(is_called) else {
            continue;
        };
        if is_passed_over(folder) {
            passed_over.insert(folder);
            continue;
        }
        let first = found.entry(folder).or_insert((place, file));
        if place < first.0 {
            *first = (place, file);
        }
    }
    let found = found.into_iter();
    let manifests = found.map(|(folder, (_, file))| (folder.to_owned(), file.to_owned()));
    (manifests.collect(), passed_over.len())
}

/// `folder` from the folder `above` it.
fn below<'a>(above: &str, folder: &'a str) -> &'a str {
    let rest = folder.strip_prefix(above).unwrap_or(folder);
    rest.strip_prefix('/').unwrap_or(rest)
}

/// Which folders below a package have packages that belong to it.
#[derive(Default)]
struct Belonging {
    members: GlobSet,
    strangers: GlobSet,
}

impl Belonging {
    fn of(package: &Package) -> Self {
        Self {
            members: patterns(&package.members),
            strangers: patterns(&package.strangers),
        }
    }

    fn has(&self, folder: &str) -> bool {
        self.members.is_match(folder) && !self.strangers.is_match(folder)
    }
}

/// These patterns as one; what is no pattern, or leads out of the project, matches nothing.
fn patterns(patterns: &[String]) -> GlobSet {
    let mut all = GlobSetBuilder::new();
    let usable = patterns
        .iter()
        .filter(|pattern| pattern.len() <= LONGEST_PATTERN);
    for pattern in usable.take(MOST_PATTERNS) {
        let glob = led_to("", pattern).map(|pattern| {
            let mut glob = GlobBuilder::new(&pattern);
            glob.literal_separator(true).build()
        });
        if let Some(Ok(glob)) = glob {
            all.add(glob);
        }
    }
    all.build().unwrap_or_default()
}
