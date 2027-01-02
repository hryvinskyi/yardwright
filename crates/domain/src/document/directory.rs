//! What the links of a project's documents lead to, and what they have to say once a document moved.

use std::collections::{BTreeSet, HashMap};

use super::path::{DocumentKind, DocumentPath, NameKey, compared};
use crate::ids::DocumentId;

/// What stands behind the name of a note, as it is compared.
const NOTE: &str = ".md";

/// A path that is or was one of a document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    /// The document.
    pub document: DocumentId,
    /// The path.
    pub path: DocumentPath,
    /// Whether it lies there.
    pub standing: Standing,
}

/// What a path is to its document.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Standing {
    /// It lies there.
    Here,
    /// It is removed and lay there last, and the links to it are still being rewritten.
    Last,
    /// It moved away, and the links that name the path are still being rewritten.
    Leaving,
    /// It moved away, and nothing is left to rewrite.
    Before,
}

/// How a link is written, which decides where it looks first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LinkForm {
    /// `[[Target]]`: from the top of the project, then by the name.
    Wiki,
    /// `[shown](target)`: from the folder of the document that has it, then like the other one.
    Markdown,
}

/// What a link says it leads to, without the heading or the label in it. An empty one is the document that
/// has the link.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Target<'t> {
    /// The words, with nothing encoded.
    pub text: &'t str,
    /// How they are written.
    pub form: LinkForm,
}

impl Target<'_> {
    /// The names of all documents that it can mean in the document at `from`. A directory that has every
    /// document with one of them says what it leads to.
    pub fn names(self, from: &DocumentPath) -> BTreeSet<NameKey> {
        let text = if self.text.is_empty() {
            from.name()
        } else {
            self.text
        };
        let ways = [Route::from_folder(from, text), Route::from_top(text)];
        let ends = ways.iter().filter_map(|way| way.parts.last());
        ends.flat_map(|end| NameKey::meant_by(end)).collect()
    }

    /// Whether it leads above the top of the project from the document at `from`.
    pub fn leads_out(self, from: &DocumentPath) -> bool {
        Route::from_folder(from, self.text).above > 0
    }
}

/// What a link leads to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Leads {
    /// One document.
    To(DocumentId),
    /// More than one has the name; nothing says which is meant.
    Among(BTreeSet<DocumentId>),
    /// None.
    Nowhere,
}

/// What a link has to say to go on leading to its document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Retold {
    /// What it says.
    Stays,
    /// This, with nothing encoded.
    To(String),
    /// No words of a link lead to the document alone.
    Unwritable,
}

/// Why a document cannot lie at a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathTaken {
    /// Another one lies there.
    By(DocumentId),
    /// Links that name the path, or the name in it, still mean another document and are being rewritten.
    BeingRewritten(DocumentId),
}

/// The paths of a project's documents: those where they lie and those where they lay. Of a removed document
/// it has paths only while links to it are being rewritten.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Directory {
    places: Vec<Held>,
    /// The places by the last part of their path, as it is compared.
    by_name: HashMap<String, Vec<usize>>,
    /// Where each document lies, or lay last.
    lies: HashMap<DocumentId, usize>,
}

#[derive(Debug, PartialEq, Eq)]
struct Held {
    place: Place,
    key: String,
}

/// Which paths a link may lead by.
type Counts = fn(Standing) -> bool;

/// Where the words of a target begin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Start {
    /// `./` or `../`: only the folder of the document that has the link.
    Folder,
    /// `/`: only the top of the project.
    Top,
    Anywhere,
}

/// A path that may lead out of the project.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Route<'p> {
    /// How many folders above the top of the project it begins.
    above: usize,
    parts: Vec<&'p str>,
}

impl Directory {
    /// Takes the places in any order. A document has at most one where it lies or lay last.
    pub fn new(places: impl IntoIterator<Item = Place>) -> Self {
        let mut directory = Self::default();
        for place in places {
            let at = directory.places.len();
            let key = compared(place.path.as_str());
            let name = last_part(&key).to_owned();
            directory.by_name.entry(name).or_default().push(at);
            match place.standing {
                Standing::Here | Standing::Last => {
                    directory.lies.insert(place.document, at);
                }
                Standing::Leaving | Standing::Before => {}
            }
            directory.places.push(Held { place, key });
        }
        directory
    }

    /// Where the document lies, or lay last.
    pub fn path_of(&self, document: DocumentId) -> Option<&DocumentPath> {
        let held = self.places.get(*self.lies.get(&document)?)?;
        Some(&held.place.path)
    }

    /// The document that `path` names: the one that lies there, else the only one that left it.
    pub fn document_at(&self, path: &DocumentPath) -> Option<DocumentId> {
        let key = compared(path.as_str());
        let there = self.places.iter().filter(|held| held.key == key);
        let mut left = BTreeSet::new();
        for Held { place, .. } in there {
            match place.standing {
                Standing::Here => return Some(place.document),
                Standing::Leaving | Standing::Before => {
                    left.insert(place.document);
                }
                Standing::Last => {}
            }
        }
        let only = left.pop_first();
        only.filter(|_| left.is_empty())
    }

    /// What `target` leads to in the document at `from`. A path where a document lay once counts only where
    /// nothing else has it.
    pub fn leads(&self, target: Target<'_>, from: &DocumentPath) -> Leads {
        led(&self.sought(target, from).0)
    }

    /// The paths that the one document to which `target` leads has left, and by which it leads there.
    pub fn left_by(&self, target: Target<'_>, from: &DocumentPath) -> Vec<&Place> {
        let (found, _) = self.sought(target, from);
        match led(&found) {
            Leads::To(_) => found
                .into_iter()
                .map(|held| &held.place)
                .filter(|place| match place.standing {
                    Standing::Leaving | Standing::Before => true,
                    Standing::Here | Standing::Last => false,
                })
                .collect(),
            Leads::Among(_) | Leads::Nowhere => Vec::new(),
        }
    }

    /// What `target` has to say in the document at `is` to lead where it led by the directory `before`, when
    /// the document lay at `was`: now, and also when no path is left to rewrite. A relative one that led to no
    /// document goes on leading to the same place.
    ///
    /// `before` is this directory itself for a link that nothing tells the age of.
    pub fn retold(
        &self,
        target: Target<'_>,
        before: &Self,
        was: &DocumentPath,
        is: &DocumentPath,
    ) -> Retold {
        if target.text.is_empty() {
            return Retold::Stays;
        }
        let (found, counts) = before.sought(target, was);
        let start = before.begun(target, was, counts);
        let document = match led(&found) {
            Leads::To(document) => document,
            Leads::Among(_) => return moved_along(target, start, was, is),
            Leads::Nowhere => {
                let start = match (Start::of(target.text), target.form) {
                    (Start::Anywhere, LinkForm::Markdown) => Start::Folder,
                    (start, LinkForm::Wiki | LinkForm::Markdown) => start,
                };
                return moved_along(target, start, was, is);
            }
        };
        let is_sure = |text: &str| {
            let target = Target { text, ..target };
            let is_led = |counts| led(&self.look(target, is, counts)) == Leads::To(document);
            is_led(is_live) && is_led(is_lasting)
        };
        // One that led by the folder has to do so still: only some programs look for it elsewhere.
        let is_beside = || self.begun(target, is, is_lasting) == Start::Folder;
        if (start != Start::Folder || is_beside()) && is_sure(target.text) {
            return Retold::Stays;
        }
        let Some(path) = self.path_of(document) else {
            return Retold::Unwritable;
        };
        let mut writings = writings(target, start, is, path).into_iter();
        writings
            .find(|text| is_sure(text))
            .map_or(Retold::Unwritable, Retold::To)
    }

    /// Whether `document`, or a new one, may lie at `path`; the documents that the path or the name in it
    /// belonged to once.
    ///
    /// # Errors
    /// [`PathTaken`] with the document in the way.
    pub fn admits(
        &self,
        path: &DocumentPath,
        document: Option<DocumentId>,
    ) -> Result<BTreeSet<DocumentId>, PathTaken> {
        let key = compared(path.as_str());
        let name = path.name_key();
        let others = self
            .places
            .iter()
            .filter(|held| Some(held.place.document) != document);
        let mut before = BTreeSet::new();
        let mut rewritten = None;
        for held in others {
            let (is_path, of) = (held.key == key, held.place.document);
            let is_name = || held.place.path.name_key() == name;
            match held.place.standing {
                Standing::Here if is_path => return Err(PathTaken::By(of)),
                Standing::Last if is_path => rewritten = Some(of),
                Standing::Leaving if is_path || is_name() => rewritten = Some(of),
                Standing::Before if is_path || is_name() => {
                    before.insert(of);
                }
                Standing::Here | Standing::Last | Standing::Leaving | Standing::Before => {}
            }
        }
        rewritten.map_or(Ok(before), |of| Err(PathTaken::BeingRewritten(of)))
    }

    /// The other documents with the name of the one at `path`.
    pub fn namesakes(&self, path: &DocumentPath, document: DocumentId) -> BTreeSet<DocumentId> {
        let name = path.name_key();
        let here = self.places.iter().filter(|held| match held.place.standing {
            Standing::Here => true,
            Standing::Last | Standing::Leaving | Standing::Before => false,
        });
        here.filter(|held| held.place.document != document && held.place.path.name_key() == name)
            .map(|held| held.place.document)
            .collect()
    }

    /// The places to which `target` leads, and which paths counted for that.
    fn sought(&self, target: Target<'_>, from: &DocumentPath) -> (Vec<&Held>, Counts) {
        let found = self.look(target, from, is_live);
        if found.is_empty() {
            (self.look(target, from, is_former), is_former)
        } else {
            (found, is_live)
        }
    }

    /// The places to which `target` leads by the paths that `counts` takes.
    fn look(&self, target: Target<'_>, from: &DocumentPath, counts: Counts) -> Vec<&Held> {
        if target.text.is_empty() {
            return self.at(from.as_str(), counts);
        }
        let in_folder = || self.on(&Route::from_folder(from, target.text), counts);
        let from_top = || self.on(&Route::from_top(target.text), counts);
        let mut found = match (Start::of(target.text), target.form) {
            (Start::Folder, _) => return in_folder(),
            (Start::Top, _) => return from_top(),
            (Start::Anywhere, LinkForm::Markdown) => in_folder(),
            (Start::Anywhere, LinkForm::Wiki) => Vec::new(),
        };
        if found.is_empty() {
            found = from_top();
        }
        if found.is_empty() {
            found = self.ending(&Route::from_top(target.text), counts);
        }
        found
    }

    /// The places at the end of the route.
    fn on(&self, route: &Route<'_>, counts: Counts) -> Vec<&Held> {
        if route.above > 0 {
            return Vec::new();
        }
        self.at(&route.parts.join("/"), counts)
    }

    fn at(&self, path: &str, counts: Counts) -> Vec<&Held> {
        self.among(path, counts, |key, wanted| key == wanted)
    }

    /// The places whose path ends with the parts of the route.
    fn ending(&self, route: &Route<'_>, counts: Counts) -> Vec<&Held> {
        if route.above > 0 {
            return Vec::new();
        }
        self.among(&route.parts.join("/"), counts, |key, wanted| {
            key.strip_suffix(wanted)
                .is_some_and(|before| before.is_empty() || before.ends_with('/'))
        })
    }

    /// The places whose path `is_one` finds to be `path`, as it is written or with what stands behind the
    /// name of a note.
    fn among(&self, path: &str, counts: Counts, is_one: fn(&str, &str) -> bool) -> Vec<&Held> {
        let written = compared(path);
        let note = format!("{written}{NOTE}");
        let mut found = Vec::new();
        for wanted in [&written, &note] {
            let named = self.by_name.get(last_part(wanted));
            let places = named.into_iter().flatten();
            let held = places.filter_map(|at| self.places.get(*at));
            let is_found = |held: &&Held| counts(held.place.standing) && is_one(&held.key, wanted);
            found.extend(held.filter(is_found));
        }
        found
    }

    /// Where `target` in the document at `from` begins in fact: one that does not say it can have found its
    /// document in the folder.
    fn begun(&self, target: Target<'_>, from: &DocumentPath, counts: Counts) -> Start {
        let start = Start::of(target.text);
        if (start, target.form) != (Start::Anywhere, LinkForm::Markdown) {
            return start;
        }
        let in_folder = self.on(&Route::from_folder(from, target.text), counts);
        if in_folder.is_empty() {
            Start::Anywhere
        } else {
            Start::Folder
        }
    }
}

impl Start {
    fn of(text: &str) -> Self {
        match text.split('/').next() {
            Some("." | "..") => Self::Folder,
            Some("") => Self::Top,
            Some(_) | None => Self::Anywhere,
        }
    }
}

impl<'p> Route<'p> {
    fn from_folder(document: &'p DocumentPath, text: &'p str) -> Self {
        let folder = document.folder().into_iter();
        Self::over(
            folder
                .flat_map(|folder| folder.split('/'))
                .chain(text.split('/')),
        )
    }

    fn from_top(text: &'p str) -> Self {
        Self::over(text.trim_start_matches('/').split('/'))
    }

    fn over(steps: impl Iterator<Item = &'p str>) -> Self {
        let mut route = Self {
            above: 0,
            parts: Vec::new(),
        };
        for step in steps {
            match step {
                "" | "." => {}
                ".." if route.parts.pop().is_none() => route.above += 1,
                ".." => {}
                _ => route.parts.push(step),
            }
        }
        route
    }
}

/// Whether links can lead there now: the paths that are being left count like those where documents lie.
const fn is_live(standing: Standing) -> bool {
    match standing {
        Standing::Here | Standing::Last | Standing::Leaving => true,
        Standing::Before => false,
    }
}

/// Whether links can lead there when nothing is left to rewrite.
const fn is_lasting(standing: Standing) -> bool {
    match standing {
        Standing::Here | Standing::Last => true,
        Standing::Leaving | Standing::Before => false,
    }
}

/// Whether links lead there only when they lead nowhere else.
const fn is_former(standing: Standing) -> bool {
    match standing {
        Standing::Before => true,
        Standing::Here | Standing::Last | Standing::Leaving => false,
    }
}

/// What a link leads to that finds these places. Two of them can be of one document.
fn led(found: &[&Held]) -> Leads {
    let documents: BTreeSet<DocumentId> = found.iter().map(|held| held.place.document).collect();
    match (documents.len(), documents.first()) {
        (1, Some(document)) => Leads::To(*document),
        (_, None) => Leads::Nowhere,
        (_, Some(_)) => Leads::Among(documents),
    }
}

fn last_part(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// What can lead from the document at `from` to `path`: first in the way that `target` does, which begins at
/// `start`.
fn writings(
    target: Target<'_>,
    start: Start,
    from: &DocumentPath,
    path: &DocumentPath,
) -> Vec<String> {
    let bare = |text: &str| -> String {
        match path.kind() {
            DocumentKind::Note => text.rsplit_once('.').map_or(text, |(title, _)| title),
            DocumentKind::File => text,
        }
        .to_owned()
    };
    let near = relative(from, &Route::from_top(path.as_str()), target);
    let ways: &[&str] = match (start, target.text.contains('/')) {
        (Start::Folder, _) => &[&near, path.as_str()],
        (Start::Top, _) => &[],
        (Start::Anywhere, true) => &[path.as_str()],
        (Start::Anywhere, false) => &[path.name(), path.as_str()],
    };
    let top = format!("/{path}");
    let ways = || ways.iter().copied().chain([top.as_str()]);
    let whole = ways().map(str::to_owned);
    if target.text.to_ascii_lowercase().ends_with(NOTE) {
        whole.chain(ways().map(bare)).collect()
    } else {
        ways().map(bare).chain(whole).collect()
    }
}

/// `target` of the document that moved from `was` to `is`, where it leads to no single document and begins at
/// `start`.
fn moved_along(target: Target<'_>, start: Start, was: &DocumentPath, is: &DocumentPath) -> Retold {
    if start != Start::Folder || was.folder() == is.folder() {
        return Retold::Stays;
    }
    let mut text = relative(is, &Route::from_folder(was, target.text), target);
    if target.text.ends_with('/') && !text.ends_with('/') {
        text.push('/');
    }
    Retold::To(text)
}

/// The way from the folder of the document at `from` to the end of `route`, written like `target`.
fn relative(from: &DocumentPath, route: &Route<'_>, target: Target<'_>) -> String {
    let folder: Vec<&str> = from
        .folder()
        .into_iter()
        .flat_map(|folder| folder.split('/'))
        .collect();
    let is_same = |(one, other): &(&&str, &&str)| compared(one) == compared(other);
    let shared = if route.above == 0 {
        folder.iter().zip(&route.parts).take_while(is_same).count()
    } else {
        0
    };
    let up = folder.len() - shared + route.above;
    let is_plain = target.form == LinkForm::Markdown && Start::of(target.text) != Start::Folder;
    let mut parts = vec![".."; up];
    if up == 0 && (!is_plain || route.parts.len() == shared) {
        parts.push(".");
    }
    parts.extend(route.parts.iter().skip(shared));
    parts.join("/")
}

#[cfg(test)]
#[path = "directory_tests.rs"]
mod tests;
