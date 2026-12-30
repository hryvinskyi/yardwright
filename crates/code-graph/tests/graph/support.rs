//! A Git checkout with a graph of it, and the words in which the tests read an answer.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

use tempfile::TempDir;
use yw_code_graph::{Asking, Graph, Limits, View};
use yw_code_languages::Languages;
use yw_code_model::answer::{Answer, Exploration, Impact, Link, Node, NodeKey, ViewSide};
use yw_code_model::names::RelativePath;

/// A checkout and the graph of it, with a directory beside it for the cache.
pub struct Checkout {
    pub temp: TempDir,
    pub root: PathBuf,
    pub graph: Graph,
}

impl Checkout {
    pub fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap().join("repo");
        fs::create_dir(&root).unwrap();
        let made = Command::new("git")
            .current_dir(&root)
            .args(["init", "-q"])
            .status()
            .unwrap();
        assert!(made.success());
        let cache = temp.path().join("cache");
        let graph = Graph::open(&root, Some(&cache), Languages::standard()).unwrap();
        Self { temp, root, graph }
    }

    pub fn of(files: &[(&str, &str)]) -> Self {
        let checkout = Self::new();
        for (path, text) in files {
            checkout.write(path, text);
        }
        checkout
    }

    /// The directory of the cache. The graph makes it when it has something to keep.
    pub fn cache(&self) -> PathBuf {
        self.temp.path().join("cache")
    }

    pub fn git(&self, args: &[&str]) -> String {
        let out = Command::new("git")
            .current_dir(&self.root)
            .args([
                "-c",
                "user.name=Tester",
                "-c",
                "user.email=tests@example.com",
                "-c",
                "commit.gpgsign=false",
                "-c",
                "core.autocrlf=false",
            ])
            .args(args)
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{args:?}: {said}");
        String::from_utf8(out.stdout).unwrap().trim().into()
    }

    pub fn write(&self, path: &str, text: &str) {
        let file = self.root.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }

    pub fn remove(&self, path: &str) {
        fs::remove_file(self.root.join(path)).unwrap();
    }

    /// Commits everything that Git does not ignore, and gives the name of the commit.
    pub fn commit(&self) -> String {
        self.git(&["add", "."]);
        self.git(&["commit", "-q", "-m", "example"]);
        self.git(&["rev-parse", "HEAD"])
    }

    /// What the working tree answers.
    pub fn explore(&self, question: &str) -> Answer<Exploration> {
        self.explore_in(&View::Working, question)
    }

    pub fn explore_in(&self, view: &View, question: &str) -> Answer<Exploration> {
        self.graph
            .explore(view, question, &Asking::default())
            .unwrap()
    }

    pub fn impact(&self, base: &str, view: &View, limits: Limits) -> Answer<Impact> {
        let asking = Asking {
            limits,
            ..Asking::default()
        };
        self.graph.impact(base, view, &asking).unwrap()
    }
}

pub fn path(text: &str) -> RelativePath {
    RelativePath::parse(text).unwrap()
}

/// `path:line:column` of the nth time that a word stands in a line, counted from one and from zero.
pub fn place(path: &str, text: &str, line: usize, word: &str, nth: usize) -> String {
    let content = text.lines().nth(line - 1).unwrap();
    let (at, _) = content.match_indices(word).nth(nth).unwrap();
    format!("{path}:{line}:{}", at + 1)
}

/// `path#qualified` of a definition.
pub fn label(key: &NodeKey) -> &str {
    let (_, told) = key.as_str().split_once(':').unwrap();
    told.rsplit_once('@').unwrap().0
}

fn told(link: &Link) -> String {
    let relation = link.relation().words();
    format!("{} {relation} {}", label(link.from()), label(link.to()))
}

/// The links of an answer, in their order.
pub fn links(answer: &Answer<Exploration>) -> Vec<String> {
    answer.result.links.iter().map(told).collect()
}

/// The links that lead to the only definition that was asked for.
pub fn uses(answer: &Answer<Exploration>) -> Vec<String> {
    let [root] = answer.result.roots.as_slice() else {
        panic!("one definition: {:?}", roots(answer));
    };
    let key = root.address.key();
    let of_root = |link: &&Link| *link.to() == key;
    answer
        .result
        .links
        .iter()
        .filter(of_root)
        .map(told)
        .collect()
}

pub fn roots(answer: &Answer<Exploration>) -> Vec<String> {
    let roots = answer.result.roots.iter();
    roots
        .map(|root| format!("{}#{}", root.address.path, root.address.qualified))
        .collect()
}

/// The definition of an answer that holds only one.
pub fn only_node(answer: &Answer<Exploration>) -> &Node {
    let [root] = answer.result.roots.as_slice() else {
        panic!("one definition: {:?}", roots(answer));
    };
    let key = root.address.key();
    let mut nodes = answer.result.nodes.iter();
    nodes.find(|node| node.key == key).unwrap()
}

/// The text of each place that a link says it stands at.
pub fn written(answer: &Answer<Exploration>, texts: &[(&str, &str)]) -> Vec<String> {
    let texts: BTreeMap<&str, &str> = texts.iter().copied().collect();
    let links = answer.result.links.iter();
    links
        .map(|link| {
            let span = link.at().span;
            let (start, end) = (span.start as usize, span.end as usize);
            texts[link.path().as_str()][start..end].to_owned()
        })
        .collect()
}

/// The gaps of an answer: the reason, the file, and the line when there is one.
pub fn gaps<T>(answer: &Answer<T>) -> Vec<String> {
    let gaps = answer.gaps().iter();
    gaps.map(|gap| {
        let path = gap.path.as_ref().map(RelativePath::as_str);
        let line = gap.site.map(|site| format!(":{}", site.place.line));
        format!(
            "{:?} {}{}",
            gap.reason,
            path.unwrap_or("-"),
            line.unwrap_or_default()
        )
    })
    .collect()
}

/// The changes of an answer, in their order.
pub fn changes(answer: &Answer<Impact>) -> Vec<String> {
    let changes = answer.result.changes.iter();
    changes
        .map(|change| {
            let sides = [&change.before, &change.after];
            let sides: Vec<_> = sides
                .into_iter()
                .flatten()
                .map(|address| format!("{}#{}", address.path, address.qualified))
                .collect();
            format!("{} {}", change.kind.words(), sides.join(" -> "))
        })
        .collect()
}

/// Who depends on what changed, in their order.
pub fn consumers(answer: &Answer<Impact>) -> Vec<String> {
    let consumers = answer.result.consumers.iter();
    consumers
        .map(|one| {
            let broken = if one.broken { "broken " } else { "" };
            let side = match one.side {
                ViewSide::Before => "before",
                ViewSide::After => "after",
            };
            format!("{broken}{side} {}", told(&one.link))
        })
        .collect()
}
