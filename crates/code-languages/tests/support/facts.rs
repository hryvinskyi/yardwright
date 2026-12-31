//! Facts of a text, and short words for them.

use yw_code_languages::Languages;
use yw_code_model::facts::{
    Candidate, Declaration, FileFacts, ModuleRef, NameGround, NamePath, Reference, Target,
};
use yw_code_model::gaps::StopReason;
use yw_code_model::names::RelativePath;
use yw_code_model::reader::Budget;
use yw_code_model::terms::{Call, Callee, Origin, Term, TermKind};

/// A budget without an end.
pub struct Unlimited;

impl Budget for Unlimited {
    fn stop(&self) -> Option<StopReason> {
        None
    }
}

pub fn path(text: &str) -> RelativePath {
    RelativePath::parse(text).unwrap()
}

/// The facts of a file, after they were checked.
pub fn facts_of(file: &str, text: &[u8]) -> FileFacts {
    facts_within(file, text, &Unlimited)
}

pub fn facts_within(file: &str, text: &[u8], budget: &dyn Budget) -> FileFacts {
    let languages = Languages::standard();
    let path = path(file);
    let adapter = languages.of(&path).expect("a language");
    let facts = adapter.extract(&path, text, budget).unwrap();
    facts.check().unwrap();
    facts
}

/// The offset of a name in a text. `name@2` is the second one that stands by itself.
pub fn offset(text: &str, mark: &str) -> u32 {
    let (name, nth) = mark
        .rsplit_once('@')
        .and_then(|(name, nth)| Some((name, nth.parse::<usize>().ok()?)))
        .unwrap_or((mark, 1));
    let word = |letter: char| letter.is_alphanumeric() || letter == '_';
    let found = text
        .match_indices(name)
        .filter(|(at, _)| {
            let ends = name.chars().next_back().is_some_and(word);
            let starts = name.chars().next().is_some_and(word);
            !(starts && text[..*at].chars().next_back().is_some_and(word))
                && !(ends && text[at + name.len()..].chars().next().is_some_and(word))
        })
        .nth(nth - 1);
    let (at, _) = found.unwrap_or_else(|| panic!("{mark} is not in {text}"));
    u32::try_from(at).unwrap()
}

/// The references that start at a name.
pub fn references_at<'a>(facts: &'a FileFacts, text: &str, mark: &str) -> Vec<&'a Reference> {
    let at = offset(text, mark);
    facts
        .references
        .iter()
        .filter(|reference| reference.site.span.start == at)
        .collect()
}

/// A declaration by its qualified name.
pub fn declared<'a>(facts: &'a FileFacts, qualified: &str) -> &'a Declaration {
    facts
        .declarations
        .iter()
        .find(|declaration| facts.qualified(declaration.id).as_deref() == Some(qualified))
        .unwrap_or_else(|| panic!("{qualified} is not declared"))
}

/// The gaps, each as its reason and the text it stands at.
pub fn gaps(facts: &FileFacts, text: &str) -> Vec<String> {
    facts
        .gaps
        .iter()
        .map(|gap| {
            let at = gap.site.map_or("the file", |site| {
                let (start, end) = (site.span.start as usize, site.span.end as usize);
                &text[start..end]
            });
            format!("{:?} {at}", gap.reason)
        })
        .collect()
}

pub fn module(module: &ModuleRef) -> String {
    match module {
        ModuleRef::Tree(segments) => segments.join("/"),
        ModuleRef::Root(segments) => format!("root:{}", segments.join("/")),
        ModuleRef::Absolute(segments) => format!("abs:{}", segments.join("/")),
        ModuleRef::Named(segments) => format!("ns:{}", segments.join("/")),
        ModuleRef::Package { name, path } => format!("{name}:{}", path.join("/")),
    }
}

fn place(candidate: &Candidate) -> String {
    format!("{}#{}", module(&candidate.module), candidate.name)
}

/// Where a name may lead: `import src/a#send`, with the rank when it is not the first and the
/// conditions when there are any.
pub fn leads(path: &NamePath) -> String {
    if path.candidates.is_empty() {
        return format!("nowhere ({})", path.written);
    }
    let candidates: Vec<String> = path
        .candidates
        .iter()
        .map(|candidate| {
            let ground = match candidate.ground {
                NameGround::SameFile => "file",
                NameGround::Import => "import",
                NameGround::SameModule => "module",
                NameGround::Glob => "glob",
                NameGround::Ambient => "ambient",
            };
            let rank = match candidate.rank {
                0 => String::new(),
                rank => format!("{rank}:"),
            };
            let conditions: Vec<&str> = candidate
                .conditions
                .iter()
                .map(|condition| condition.as_str())
                .collect();
            let under = if conditions.is_empty() {
                String::new()
            } else {
                format!(" if {}", conditions.join(", "))
            };
            format!("{rank}{ground} {}{under}", place(candidate))
        })
        .collect();
    candidates.join(" or ")
}

fn named(path: &NamePath) -> String {
    match path.candidates.as_slice() {
        [] => path.written.clone(),
        candidates => {
            let places: Vec<String> = candidates.iter().map(place).collect();
            places.join(" or ")
        }
    }
}

/// Where a reference leads.
pub fn target(target: &Target) -> String {
    match target {
        Target::Path(path) => leads(path),
        Target::Member { receiver, name } => format!("{} . {name}", term(receiver)),
        Target::Dynamic => "dynamic".to_owned(),
    }
}

/// A type in short: `~` behind one that is assumed and `^` behind one that is inferred.
pub fn term(own: &Term) -> String {
    let list = |terms: &[Term], between: &str| {
        let terms: Vec<String> = terms.iter().map(term).collect();
        terms.join(between)
    };
    let kind = match &own.kind {
        TermKind::Unknown(reason) => return format!("?{reason:?}"),
        TermKind::Null => "null".to_owned(),
        TermKind::Builtin(name) => name.clone(),
        TermKind::Named { path, arguments } if arguments.is_empty() => named(path),
        TermKind::Named { path, arguments } => {
            format!("{}<{}>", named(path), list(arguments, ", "))
        }
        TermKind::Parameter { name, bounds } => {
            let bounds: Vec<String> = bounds.iter().map(named).collect();
            format!("({name}: {})", bounds.join(" + "))
        }
        TermKind::This => "this".to_owned(),
        TermKind::Parent => "parent".to_owned(),
        TermKind::Class(of) => format!("class {}", term(of)),
        TermKind::Function { result } => format!("fn -> {}", term(result)),
        TermKind::ResultOf(Call { callee, arguments }) => {
            let of = match callee {
                Callee::Path(path) => named(path),
                Callee::Member { receiver, name } => format!("{}.{name}", term(receiver)),
            };
            if arguments.is_empty() {
                format!("{of}()")
            } else {
                format!("{of}<{}>()", list(arguments, ", "))
            }
        }
        TermKind::ValueOf(path) => format!("value {}", named(path)),
        TermKind::Member { receiver, name } => format!("{}.{name}", term(receiver)),
        TermKind::Element(of) => format!("each {}", term(of)),
        TermKind::Place { of, at } => format!("{}[{at}]", term(of)),
        TermKind::Awaited(of) => format!("await {}", term(of)),
        TermKind::Union(terms) => format!("({})", list(terms, " | ")),
        TermKind::Without { term: of, removed } => format!("({} - {})", term(of), term(removed)),
        TermKind::Only { term: of, kept } => format!("({} & {})", term(of), term(kept)),
        TermKind::AsContract { of, contract } => format!("({} as {})", term(of), term(contract)),
    };
    let origin = match own.origin {
        Origin::Declared => "",
        Origin::Inferred => "^",
        Origin::Assumed => "~",
    };
    format!("{kind}{origin}")
}
