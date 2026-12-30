//! A made-up checkout and the edits that are made to it, the same for the same seed.

use std::collections::BTreeMap;

use yw_code_model::digest::Digest;
use yw_code_model::facts::{LocalId, ModuleRef, ReferenceRole};
use yw_code_model::names::{BuildId, Directory, Ecosystem};
use yw_code_model::packages::Package;
use yw_code_model::publication::FactsEnd;
use yw_code_model::reader::{BindingSource, BindingTarget, OutsideTarget};
use yw_code_model::snapshot::Revision;
use yw_code_store::{BoundPair, CoveredFile};

use crate::support::{Checkout, path, revision};

const NAMES: [&str; 5] = ["send", "carry", "fetch", "open", "draw"];
const TYPES: [&str; 4] = ["Store", "Base", "Sender", "Shelf"];
/// The files that come, go and change. The files that only ask stand apart from them.
const PLACES: [&str; 8] = [
    "src/a.rs",
    "src/b.rs",
    "src/b/deep.rs",
    "src/new.rs",
    "src/z.rs",
    "lib/one.py",
    "lib/two.py",
    "lib/three.py",
];

/// What a build said.
#[derive(Clone)]
pub struct Word {
    pub artifact: u32,
    pub revision: Revision,
    pub covered: Vec<CoveredFile>,
    pub pairs: Vec<BoundPair>,
}

pub struct World {
    pub checkout: Checkout,
    /// What each build said last.
    pub words: BTreeMap<&'static str, Word>,
    /// Whether the last edit was that a build spoke.
    pub bound_anew: bool,
    /// The text of each file before its last change, for those that had one.
    earlier: BTreeMap<String, String>,
    random: u64,
    count: u32,
}

impl World {
    pub fn new(seed: u64) -> Self {
        let mut world = Self {
            checkout: Checkout::default(),
            words: BTreeMap::new(),
            bound_anew: false,
            earlier: BTreeMap::new(),
            random: seed.wrapping_mul(0x9e37_79b9_7f4a_7c15),
            count: 0,
        };
        world
            .checkout
            .write("src/lib.rs", "child src::a\nchild src::b\n");
        world.checkout.write(
            "src/a.rs",
            "fn send\ntype Store : Base\n  fn open\nimpl Sender for Store\n  fn send\n",
        );
        world.checkout.write(
            "src/b.rs",
            "child src::b::deep\npub use src::a::*\nfn carry\ntype Base\n  fn fetch\n",
        );
        world.checkout.write("lib/one.py", "module shop\nfn draw\n");
        for name in ["ask/one.rs", "ask/two.rs", "src/b/deep.rs"] {
            world.checkout.write(name, &questions());
        }
        world.change_packages();
        world.bind();
        world
    }

    fn below(&mut self, most: usize) -> usize {
        // xorshift64
        self.random ^= self.random << 13;
        self.random ^= self.random >> 7;
        self.random ^= self.random << 17;
        usize::try_from(self.random % u64::try_from(most).unwrap()).unwrap()
    }

    fn one_of<'a>(&mut self, all: &[&'a str]) -> &'a str {
        all[self.below(all.len())]
    }

    /// Makes one edit and says which.
    pub fn edit(&mut self) -> String {
        let before = self.checkout.files.clone();
        let told = self.change();
        for (path, text) in before {
            if self.checkout.files.get(&path) != Some(&text) {
                self.earlier.insert(path, text);
            }
        }
        told
    }

    fn change(&mut self) -> String {
        self.count += 1;
        self.bound_anew = false;
        let place = self.one_of(&PLACES);
        let name = self.one_of(&NAMES);
        let (one, other) = (self.one_of(&TYPES), self.one_of(&TYPES));
        match self.below(19) {
            0 => self.add(place, &format!("fn {name}")),
            1 => self.add(place, &format!("type {one} : {other}\n  fn {name}")),
            2 => self.add(place, &format!("impl {other} for {one}\n  fn {name}")),
            3 => self.add(place, &format!("impl {one}\n  fn {name}")),
            4 => self.add(place, &format!("use src::a::{name} as other{}", self.count)),
            5 => self.add(place, &format!("pub use src::a::{name}")),
            6 => self.add(place, "pub use shop::*"),
            7 | 8 => self.take_a_line(place),
            9 => self.rename(place, name),
            10 => self.remove(place),
            11 => self.condition(),
            12 => {
                self.change_packages();
                "packages".to_owned()
            }
            13 | 14 => self.bind(),
            15 => self.shift(place),
            _ => self.go_back(place),
        }
    }

    /// Adds a statement behind the others of a file, which is made when it is not there.
    fn add(&mut self, place: &str, statement: &str) -> String {
        let first = if place.starts_with("lib/") {
            "module shop\n"
        } else {
            ""
        };
        let files = &mut self.checkout.files;
        let text = files
            .entry(place.to_owned())
            .or_insert_with(|| first.to_owned());
        text.push_str(statement);
        text.push('\n');
        format!("{place} gains {statement:?}")
    }

    fn lines(&self, place: &str) -> Option<Vec<String>> {
        let text = self.checkout.files.get(place)?;
        Some(text.lines().map(str::to_owned).collect())
    }

    fn put(&mut self, place: &str, lines: &[String]) {
        self.checkout
            .write(place, &format!("{}\n", lines.join("\n")));
    }

    fn take_a_line(&mut self, place: &str) -> String {
        let Some(mut lines) = self.lines(place) else {
            return format!("{place} is not there");
        };
        let at = self.below(lines.len());
        let taken = lines.remove(at);
        self.put(place, &lines);
        format!("{place} loses {taken:?}")
    }

    /// Gives the first declaration of a file another name of the same length or not.
    fn rename(&mut self, place: &str, name: &str) -> String {
        let Some(mut lines) = self.lines(place) else {
            return format!("{place} is not there");
        };
        let Some(line) = lines.iter_mut().find(|line| line.trim().starts_with("fn ")) else {
            return format!("{place} has no function");
        };
        let old = line.clone();
        let indent = if line.starts_with("  ") { "  " } else { "" };
        *line = format!("{indent}fn {name}");
        self.put(place, &lines);
        format!("{place} renames {old:?} to {name}")
    }

    /// Removes a file, or gives it another path.
    fn remove(&mut self, place: &str) -> String {
        let Some(text) = self.checkout.files.remove(place) else {
            return self.add(place, "fn send");
        };
        let to = self.one_of(&PLACES);
        if self.checkout.files.contains_key(to) || self.below(2) == 0 {
            return format!("{place} goes");
        }
        self.checkout.write(to, &text);
        format!("{place} moves to {to}")
    }

    /// Puts a condition on a module from the file above it, or takes it away.
    fn condition(&mut self) -> String {
        let text = self.checkout.files["src/lib.rs"].clone();
        let module = self.one_of(&["child src::a", "child src::b"]);
        let changed: Vec<String> = text
            .lines()
            .map(|line| match line.strip_prefix(module) {
                Some("") => format!("{module} if unix"),
                Some(_) => module.to_owned(),
                None => line.to_owned(),
            })
            .collect();
        self.put("src/lib.rs", &changed);
        format!("src/lib.rs has {changed:?}")
    }

    /// Gives a file the text it had before its last change, as a change of the branch does.
    fn go_back(&mut self, place: &str) -> String {
        let Some(text) = self.earlier.get(place).cloned() else {
            return format!("{place} was never another");
        };
        self.checkout.write(place, &text);
        format!("{place} is again what it was")
    }

    /// Moves everything in a file one line on.
    fn shift(&mut self, place: &str) -> String {
        let Some(text) = self.checkout.files.get(place) else {
            return format!("{place} is not there");
        };
        let shifted = format!("\n{text}");
        self.checkout.write(place, &shifted);
        format!("{place} moves on by a line")
    }

    pub fn change_packages(&mut self) {
        self.count += 1;
        self.checkout.packages = vec![Package {
            name: "widgets".into(),
            version: Some(format!("1.{}", self.count)),
            ecosystem: Ecosystem::cargo(),
            directory: Directory::root(),
            manifest: path("Cargo.toml"),
            roots: Vec::new(),
            dependencies: Vec::new(),
            features: BTreeMap::new(),
        }];
    }

    /// A build of a revision of its own binds the questions for bindings, most of them as before. Now
    /// and then it takes the index of the other build instead.
    fn bind(&mut self) -> String {
        let (name, other) = match self.below(2) {
            0 => ("linux", "macos"),
            _ => ("macos", "linux"),
        };
        self.bound_anew = true;
        if self.below(3) == 0
            && let Some(word) = self.words.get(other).cloned()
        {
            self.words.insert(name, word);
            return format!("{name} takes the index of {other}");
        }
        let mut asked = Vec::new();
        let mut declared = Vec::new();
        for (path, facts) in self.checkout.facts() {
            let end = |local: LocalId| FactsEnd {
                path: path.clone(),
                facts: facts.canonical().unwrap().digest(),
                local,
            };
            let questions = facts.references.iter().filter(|reference| {
                reference.role == ReferenceRole::Value && reference.name == "bindings"
            });
            asked.extend(questions.map(|reference| end(reference.id)));
            let declarations = facts.declarations.iter();
            declared.extend(declarations.map(|declaration| end(declaration.id)));
        }
        let before = self.words.remove(name).map(|word| word.pairs);
        let before = before.unwrap_or_default();
        let mut pairs = Vec::new();
        for reference in asked {
            let same = before.iter().find(|pair| pair.reference == reference);
            let target = match (same, self.below(5)) {
                (Some(pair), 0..=2) => pair.target.clone(),
                (_, 3) => BindingTarget::Outside(outside(self.count)),
                _ => BindingTarget::Here(declared[self.below(declared.len())].clone()),
            };
            pairs.push(BoundPair { reference, target });
        }
        let files = self.checkout.files.keys();
        let word = Word {
            artifact: self.count,
            revision: revision(if self.count.is_multiple_of(2) {
                'a'
            } else {
                'b'
            }),
            covered: files.map(|file| self.checkout.covered(file)).collect(),
            pairs,
        };
        self.words.insert(name, word);
        format!("{name} binds")
    }
}

/// A declaration of a package outside. Some state a module and a version.
fn outside(number: u32) -> OutsideTarget {
    let states = number.is_multiple_of(2);
    OutsideTarget {
        ecosystem: Ecosystem::cargo(),
        package: "mail".into(),
        module: states.then(|| ModuleRef::Absolute(vec!["mail".into()])),
        name: format!("push{}", number % 3),
        versions: states.then(|| "1.0.0".into()).into_iter().collect(),
    }
}

/// A build by its name and the number of its artifact.
pub fn build(name: &str, artifact: u32) -> BindingSource {
    BindingSource::Build {
        build: BuildId::parse(name).unwrap(),
        indexer: "indexer".into(),
        version: "1".into(),
        artifact: Digest::of(&artifact.to_be_bytes()),
    }
}

/// Every question of every name, and some of what is never there.
fn questions() -> String {
    let mut text = String::new();
    for name in NAMES.iter().chain(&["absent"]) {
        for module in ["src::a", "src::b", "src::new", "shop"] {
            text.push_str(&format!("call {module}::{name}\n"));
        }
        text.push_str(&format!("call {name}\n"));
        for owner in TYPES {
            text.push_str(&format!("call {owner}.{name}\n"));
        }
    }
    for name in TYPES {
        text.push_str(&format!(
            "ask subtypes {name}\nask implementations {name}\n"
        ));
    }
    for place in PLACES {
        text.push_str(&format!("ask file {place}\n"));
    }
    text.push_str("ask packages\nask bindings\n");
    text
}
