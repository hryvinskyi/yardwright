//! What stands around a definition, and which type a value has.

use std::collections::{BTreeMap, BTreeSet};

use yw_code_graph::Over;
use yw_code_model::answer::{
    Answer, Exploration, Found, FoundBy, Fragment, Implementation, Link, LocalDifference, Meaning,
    Node, NodeKey, PathBetween, RelatedTest, Root, TypeAnswer,
};
use yw_code_model::digest::Digest;
use yw_code_model::evidence::{Confidence, Evidence, Step, TestResult};
use yw_code_model::gaps::StopReason;
use yw_code_model::names::RepositoryId;
use yw_code_model::place::Span;
use yw_code_model::terms::Origin;
use yw_secret::model::shown;

use super::team::over;
use super::{Parts, at, count, definition, gap, named, safe_lines, view};
use crate::commands::work::quoted;

/// The most gaps that are told one by one.
const MOST_GAPS: usize = 20;

/// The definitions of an answer by the names that its other parts have for them.
pub(super) struct Nodes<'a> {
    by_key: BTreeMap<&'a NodeKey, &'a Node>,
    /// The repository that was asked.
    home: &'a RepositoryId,
}

impl<'a> Nodes<'a> {
    pub(super) fn of(nodes: &'a [Node], home: &'a RepositoryId) -> Self {
        let by_key = nodes.iter().map(|node| (&node.key, node)).collect();
        Self { by_key, home }
    }

    /// The name of a definition; its key when the answer does not describe it.
    fn name(&self, key: &NodeKey) -> String {
        match self.by_key.get(key) {
            Some(node) => named(&node.address, self.home),
            None => shown(key.as_str()),
        }
    }

    /// The name and the place.
    fn definition(&self, key: &NodeKey) -> String {
        match self.by_key.get(key) {
            Some(node) => definition(&node.address, self.home),
            None => shown(key.as_str()),
        }
    }

    fn is_test(&self, key: &NodeKey) -> bool {
        self.by_key.get(key).is_some_and(|node| node.test)
    }

    /// One use, with the place that says so.
    pub(super) fn link(&self, link: &Link) -> String {
        let test = if self.is_test(link.from()) {
            "[test] "
        } else {
            ""
        };
        let mut told = format!(
            "{test}{}  {}  {}  {}",
            self.name(link.from()),
            link.relation().words(),
            self.name(link.to()),
            at(link.path(), link.at())
        );
        if link.distance() > 1 {
            told = format!("{told}  ({} steps away)", link.distance());
        }
        match link.confidence() {
            Confidence::Proven => match program(link) {
                Some(program) => format!("{told}  as {program} says"),
                None => told,
            },
            Confidence::Observed => format!("{told}  seen when it ran"),
            Confidence::Possible => format!("{told}\n      {}", doubt(link)),
        }
    }
}

/// What an answer is told with that does not stand in it.
#[derive(Default)]
pub(in crate::commands::code) struct Beside<'a> {
    /// Whether an allowed program may settle uses that are only possible.
    pub can_verify: bool,
    /// The published commit under the files that answered.
    pub restored: Option<&'a Over>,
    /// The options with which published code was asked, as they are typed.
    pub options: Option<&'a str>,
}

pub(in crate::commands::code) fn exploration(
    answer: &Answer<Exploration>,
    beside: &Beside<'_>,
) -> String {
    let result = &answer.result;
    let home = &answer.actual.repository;
    let nodes = Nodes::of(&result.nodes, home);
    let mut told = Parts::new(head(answer, beside.restored));
    let first = result.roots.first();
    match answer.found() {
        Found::Yes => {}
        Found::No => told.say("There is no such definition."),
        Found::Ambiguous => {
            let mut sentence = "Several definitions fit.".to_owned();
            if let Some(address) = first.map(|root| &root.address) {
                let place = address.site.place;
                let place = format!("{}:{}:{}", address.path, place.line, place.column);
                let place = shown(&quoted(&place));
                let options = beside.options.map(|options| format!("{} ", shown(options)));
                let options = options.unwrap_or_default();
                sentence =
                    format!("{sentence} Ask for one by its place: yw explore {options}{place}");
            }
            told.say(&sentence);
        }
        Found::Incomplete => {
            told.say("No such definition was found, and not everything is known.");
        }
    }
    let roots = result.roots.iter();
    told.add("Found", roots.map(|root| found(root, home)));
    by_meaning(&mut told, result);
    let is_sure = |link: &&Link| match link.confidence() {
        Confidence::Proven | Confidence::Observed => true,
        Confidence::Possible => false,
    };
    let (sure, possible): (Vec<_>, Vec<_>) = result.links.iter().partition(is_sure);
    told.add("Proven uses", sure.into_iter().map(|one| nodes.link(one)));
    told.add(
        "Possible uses",
        possible.into_iter().map(|one| nodes.link(one)),
    );
    let paths = result.paths.iter();
    told.add("Ways between them", paths.map(|path| way(path, &nodes)));
    surroundings(
        &mut told,
        &nodes,
        &result.implementations,
        &result.tests,
        &result.fragments,
    );
    said(&mut told, answer);
    tail(&mut told, answer, beside);
    verify(&mut told, beside);
    told.end()
}

/// A definition that the question led to. What only likeness of meaning led to is marked.
fn found(root: &Root, home: &RepositoryId) -> String {
    let told = definition(&root.address, home);
    match root.found_by {
        FoundBy::Meaning => format!("{told}  {}", root.found_by.words()),
        FoundBy::Address | FoundBy::Name | FoundBy::Words | FoundBy::Other => told,
    }
}

/// Whether definitions were looked for by meaning, for a question that names none.
fn by_meaning(told: &mut Parts, result: &Exploration) {
    let Some(meaning) = result.meaning else {
        return;
    };
    told.say(match meaning {
        Meaning::Used => {
            "Definitions were looked for by the words of the question and by its meaning. That a definition is close in meaning does not say that it is related."
        }
        Meaning::Off => {
            "Definitions were looked for by the words of the question only. Matching by meaning is off on this server."
        }
        Meaning::NotReady => {
            "Definitions were looked for by the words of the question only. Matching by meaning was not ready for this answer."
        }
    });
    if result.meaning_left_out > 0 {
        let left_out = count(result.meaning_left_out, "definition");
        told.say(&format!(
            "The repository has too many definitions to compare all by meaning; {left_out} left out."
        ));
    }
}

pub(in crate::commands::code) fn types(answer: &Answer<TypeAnswer>, beside: &Beside<'_>) -> String {
    let result = &answer.result;
    let mut told = Parts::new(format!(
        "{}\n{}",
        head(answer, beside.restored),
        at(&result.at.path, result.at.site)
    ));
    match answer.found() {
        Found::Yes | Found::Ambiguous => {}
        Found::No => told.say("Nothing with a type stands there."),
        Found::Incomplete => told.say("The type is not known."),
    }
    let variants = result.variants.iter().map(|variant| {
        let mut line = shown(&variant.name);
        if let Some(address) = &variant.address {
            line = format!("{line}  {}", at(&address.path, address.site));
        }
        line = format!("{line}  [{}]", variant.confidence.words());
        for one in &variant.steps {
            line = format!("{line}\n    {}", step(one));
        }
        line
    });
    told.add("Types", variants);
    told.add("What says so", result.steps.iter().map(step));
    tail(&mut told, answer, beside);
    told.end()
}

/// The state that answered, the published one that it lies on, and those of the other repositories that were
/// read.
pub(super) fn head<T>(answer: &Answer<T>, restored: Option<&Over>) -> String {
    let version = &answer.actual;
    let snapshot = version.snapshot.to_string();
    let files = view(version.layer, &version.revision);
    let mut told = format!("{files} · snapshot {snapshot:.12}");
    if let Some(restored) = restored {
        told = format!("{told}\n{}", over(restored));
    }
    for other in &answer.also {
        let files = view(other.layer, &other.revision);
        told = format!(
            "{told}\nwith {} · {files}",
            shown(other.repository.as_str())
        );
    }
    told
}

/// What may run in the place of a definition, the tests, and the code.
pub(super) fn surroundings(
    told: &mut Parts,
    nodes: &Nodes<'_>,
    implementations: &[Implementation],
    tests: &[RelatedTest],
    fragments: &[Fragment],
) {
    let all = implementations.iter();
    let (for_tests, shipped): (Vec<_>, Vec<_>) =
        all.partition(|one| nodes.is_test(&one.implementation));
    let line = |one: &Implementation| {
        let what = nodes.definition(&one.implementation);
        format!("{what}  [{}]", one.confidence.words())
    };
    told.add(
        "What may run in its place",
        shipped.into_iter().map(|one| {
            let chosen = one.chosen_by.as_deref().map(shown);
            let chosen = chosen.unwrap_or_else(|| "something the graph does not name".to_owned());
            format!("{}\n      chosen by {chosen}", line(one))
        }),
    );
    let for_tests = for_tests.into_iter().map(line);
    told.add("What may run in its place, for tests only", for_tests);
    let mut reports = Reports::new();
    for one in tests {
        let seen = coverage(one).map(|(report, _)| report);
        reports.entry(run(one)).or_default().extend(seen);
    }
    let line = |one: &RelatedTest| {
        let is_in_several = reports.get(&run(one)).is_some_and(|all| all.len() > 1);
        test(one, nodes, is_in_several)
    };
    told.add("Tests", tests.iter().map(line));
    told.add(
        "Code",
        fragments.iter().map(|one| fragment(one, nodes.home)),
    );
}

/// What programs outside said that is no part of the graph.
pub(super) fn said<T>(told: &mut Parts, answer: &Answer<T>) {
    let lines = answer.said.iter().flat_map(|one| {
        let mut head = format!("{} {}", one.program, shown(&one.version));
        head = format!("{head}  {}", one.operation.words());
        if let Some(about) = &one.about {
            head = format!("{head} of {}", definition(about, &answer.actual.repository));
        }
        let places = one.places.iter();
        let places = places.map(|place| format!("  {}", at(&place.path, place.site)));
        let text = one.text.as_deref().map(bars);
        std::iter::once(head).chain(places).chain(text)
    });
    told.add("Said by programs outside, and not checked", lines);
}

/// The way to more, where a program may settle what is only possible.
pub(super) fn verify(told: &mut Parts, beside: &Beside<'_>) {
    if beside.can_verify {
        told.say("--verify asks the allowed programs about the uses that are only possible.");
    }
}

/// What is not known, and how to see more.
pub(super) fn tail<T>(told: &mut Parts, answer: &Answer<T>, beside: &Beside<'_>) {
    let gaps = answer.gaps();
    let others = gaps.len().saturating_sub(MOST_GAPS);
    let others = (others > 0).then(|| format!("and {others} more, which --json tells"));
    let lines = gaps.iter().take(MOST_GAPS).map(gap);
    told.add("Not known", lines.chain(others));
    if let Some(reason) = answer.stopped() {
        let way = match reason {
            StopReason::Depth => "--depth takes it further.",
            // The server decides how long it works on a question.
            StopReason::Time if beside.options.is_some() => {
                "A smaller --depth may bring all of it."
            }
            StopReason::Time => "--time gives it more seconds.",
            StopReason::Nodes | StopReason::Size | StopReason::Other => {
                "There is more than one part holds."
            }
        };
        told.say(&format!("The answer ended at {}. {way}", reason.words()));
    }
    if let Some(more) = &answer.more {
        let more = shown(more.as_str());
        told.say(&format!(
            "Ask the same question again to go on, with --continue {more}"
        ));
    }
}

/// The program outside whose word a proven use rests on.
fn program(link: &Link) -> Option<String> {
    link.evidence().iter().find_map(|evidence| match evidence {
        Evidence::Adapter { id, version, .. } => Some(format!("{id} {}", shown(version))),
        Evidence::Declared { .. }
        | Evidence::Build { .. }
        | Evidence::Manifest { .. }
        | Evidence::Interface { .. }
        | Evidence::Coverage { .. }
        | Evidence::Name
        | Evidence::Other => None,
    })
}

/// Why a use is only possible: the first thing on the way that nothing states.
fn doubt(link: &Link) -> String {
    for evidence in link.evidence() {
        match evidence {
            Evidence::Declared { steps } => {
                let is_weak = |step: &&Step| step.origin != Origin::Declared;
                if let Some(weak) = steps.iter().find(is_weak) {
                    let place = at(&weak.path, weak.site);
                    return format!(
                        "because its type is only {} at {place}",
                        weak.origin.words()
                    );
                }
            }
            Evidence::Name => return "because only the name is the same".to_owned(),
            Evidence::Build { .. }
            | Evidence::Adapter { .. }
            | Evidence::Manifest { .. }
            | Evidence::Interface { .. }
            | Evidence::Coverage { .. }
            | Evidence::Other => {}
        }
    }
    "because the code does not settle it".to_owned()
}

fn step(step: &Step) -> String {
    let mut told = format!("{}  {}", at(&step.path, step.site), step.what.words());
    if let Some(address) = &step.address {
        told = format!("{told}  {}", shown(&address.qualified));
    }
    match step.origin {
        Origin::Declared => told,
        Origin::Inferred | Origin::Assumed => format!("{told}  [{}]", step.origin.words()),
    }
}

fn way(path: &PathBetween, nodes: &Nodes<'_>) -> String {
    let ends = || format!("{} and {}", nodes.name(&path.from), nodes.name(&path.to));
    match path.found {
        Found::Yes | Found::Ambiguous => {}
        Found::No => return format!("none between {}", ends()),
        Found::Incomplete => {
            return format!("none found between {}, and not all was looked at", ends());
        }
    }
    let mut told = nodes.name(&path.from);
    let mut here = &path.from;
    for link in &path.links {
        let (arrow, next) = if link.from() == here {
            ("→", link.to())
        } else {
            ("←", link.from())
        };
        told = format!("{told} {arrow} {}", nodes.name(next));
        here = next;
    }
    told
}

/// The reports of coverage that saw a test run a definition.
type Reports<'a> = BTreeMap<Run<'a>, BTreeSet<&'a Digest>>;

/// A definition, and the name in the report of the test that ran it.
type Run<'a> = (&'a NodeKey, Option<&'a str>);

fn run(test: &RelatedTest) -> Run<'_> {
    (&test.of, test.name.as_deref())
}

/// The reports that speak of a test, with what they say of its end.
fn coverage(test: &RelatedTest) -> impl Iterator<Item = (&Digest, TestResult)> {
    test.evidence.iter().filter_map(|evidence| match evidence {
        Evidence::Coverage { report, result, .. } => Some((report, *result)),
        Evidence::Declared { .. }
        | Evidence::Build { .. }
        | Evidence::Adapter { .. }
        | Evidence::Manifest { .. }
        | Evidence::Interface { .. }
        | Evidence::Name
        | Evidence::Other => None,
    })
}

/// A test, and what it has to do with a definition. The report is named where several speak of the same.
fn test(test: &RelatedTest, nodes: &Nodes<'_>, is_in_several: bool) -> String {
    let of = nodes.name(&test.of);
    let name = match (&test.test, &test.name) {
        (Some(key), _) => nodes.definition(key),
        (None, Some(name)) => shown(name),
        (None, None) => "a test that the report does not name".to_owned(),
    };
    if !test.observed {
        return format!("{name}  calls lead to {of}; nothing shows that it ran it");
    }
    let results: Vec<_> = coverage(test)
        .map(|(report, result)| {
            if is_in_several {
                format!(
                    "{} in the report {:.12}",
                    result.words(),
                    report.to_string()
                )
            } else {
                result.words().to_owned()
            }
        })
        .collect();
    format!("{name}  ran {of}: {}", results.join(", "))
}

/// The text of a definition, and what the working tree has instead.
fn fragment(fragment: &Fragment, home: &RepositoryId) -> String {
    let address = &fragment.address;
    let told = definition(address, home);
    let Some(text) = &fragment.text else {
        return format!("{told}\n    the file is no longer the one that was read");
    };
    let told = format!("{told}{}", code(text, address.extent));
    let local = match &fragment.local {
        None => return told,
        Some(LocalDifference::Changed { site, extent, text }) => {
            let place = at(&address.path, *site);
            format!(
                "the working tree has another text, {place}{}",
                code(text, *extent)
            )
        }
        Some(LocalDifference::DefinitionMissing) => {
            "the working tree has the file without this definition".to_owned()
        }
        Some(LocalDifference::FileMissing) => "the working tree does not have this file".to_owned(),
        Some(LocalDifference::NotCompared) => {
            "it is not known whether the working tree has the same".to_owned()
        }
    };
    format!("{told}\n    {local}")
}

/// The beginning of a definition, each line behind a bar, so that nothing in it is taken for a line of
/// the answer.
fn code(text: &str, extent: Span) -> String {
    let mut told = if text.is_empty() {
        String::new()
    } else {
        format!("\n{}", bars(text))
    };
    let length = u64::from(extent.end.saturating_sub(extent.start));
    let left = length.saturating_sub(text.len().try_into().unwrap_or(u64::MAX));
    if left > 1 {
        told = format!("{told}\n    and {}", count(left, "more byte"));
    }
    told
}

/// The lines of a text that somebody else wrote, each behind a bar.
fn bars(text: &str) -> String {
    let lines = safe_lines(text)
        .into_iter()
        .map(|line| format!("    | {line}"));
    lines.collect::<Vec<_>>().join("\n")
}
