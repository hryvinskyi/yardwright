//! Types as comments write them.

use yw_code_model::place::Span;
use yw_code_model::terms::{DEEPEST_TERM, Origin, Term, TermKind};

use super::Meaning;
use crate::parts::source::Source;
use crate::parts::terms::{assumed, builtin, function, nameless, null, stated, union, unknown};

/// How deep types may lie in each other. What lies deeper would be kept by no type.
const DEEPEST: usize = DEEPEST_TERM;

/// Reads the text behind a tag from its beginning.
pub(super) struct Types<'t, 'm> {
    text: &'t str,
    /// Where the text starts in the file.
    start: usize,
    /// How far it was read.
    at: usize,
    /// Where the last word starts.
    last: usize,
    depth: usize,
    source: &'m Source<'t>,
    meaning: &'m Meaning<'m>,
    /// The names of classes that were read.
    pub(super) names: Vec<&'t str>,
}

/// What the types of the language and of the tools stand for.
enum Known {
    /// A type without anything inside.
    Plain(&'static str),
    /// Values that lie in it, of which the type of the last argument tells.
    Collection(&'static str),
    Callable,
    Null,
    /// It is the name of something else.
    Name,
}

impl<'t, 'm> Types<'t, 'm> {
    pub(super) fn new(
        text: &'t str,
        start: usize,
        source: &'m Source<'t>,
        meaning: &'m Meaning<'m>,
    ) -> Self {
        Self {
            text,
            start,
            at: 0,
            last: 0,
            depth: 0,
            source,
            meaning,
            names: Vec::new(),
        }
    }

    /// The type that stands here; none when it is none or one that is not understood. What stands
    /// inside others is read up to a depth that every type keeps.
    pub(super) fn read(&mut self) -> Option<Term> {
        if self.depth == DEEPEST {
            return None;
        }
        self.depth += 1;
        let read = self.either();
        self.depth -= 1;
        read
    }

    /// The variable that stands here, without its sign.
    pub(super) fn variable(&mut self) -> Option<&'t str> {
        self.blanks();
        while self.eat("&") || self.eat("...") {}
        let name = self.word()?.strip_prefix('$')?;
        self.last += 1;
        (!name.is_empty()).then_some(name)
    }

    /// Where the last word stands.
    pub(super) fn last(&self) -> Span {
        self.span_from(self.last)
    }

    /// A method as `static Type name(` with the type and `static` left out or not.
    pub(super) fn method(&mut self) -> Option<(&'t str, Span, Term)> {
        self.blanks();
        let before = self.at;
        let is_static = self.word() == Some("static") && self.rest().starts_with([' ', '\t']);
        if !is_static {
            self.at = before;
        }
        self.blanks();
        let from = self.at;
        let found = self.names.len();
        let mut result = unknown(self.span_from(from));
        let name = self.word();
        if name.is_none() || !self.rest().starts_with('(') {
            self.at = from;
            result = self.read()?;
            self.blanks();
            let name = self.word()?;
            return self
                .rest()
                .starts_with('(')
                .then(|| (name, self.last(), result));
        }
        self.names.truncate(found);
        Some((name?, self.last(), result))
    }

    fn either(&mut self) -> Option<Term> {
        self.blanks();
        let from = self.at;
        if self.eat("?") {
            let own = self.both()?;
            let at = self.span_from(from);
            return Some(assumed(union([own, assumed(null(at))], at)?));
        }
        let mut parts = vec![self.both()?];
        while self.goes_on_with("|") {
            parts.push(self.both()?);
        }
        if parts.len() == 1 {
            return parts.pop();
        }
        Some(assumed(union(parts, self.span_from(from))?))
    }

    fn both(&mut self) -> Option<Term> {
        self.blanks();
        let from = self.at;
        let mut own = self.with_brackets()?;
        while self.goes_on_with("&") {
            let kept = Box::new(self.with_brackets()?);
            let term = Box::new(own);
            own = assumed(stated(TermKind::Only { term, kept }, self.span_from(from)));
        }
        Some(own)
    }

    /// A type with `[]` behind it for each list around it.
    fn with_brackets(&mut self) -> Option<Term> {
        self.blanks();
        let from = self.at;
        let mut own = self.single()?;
        while self.eat("[]") {
            own = self.list_of(own, from);
        }
        Some(own)
    }

    fn list_of(&self, element: Term, from: usize) -> Term {
        assumed(nameless("array", vec![element], self.span_from(from)))
    }

    fn single(&mut self) -> Option<Term> {
        let from = self.at;
        if self.eat("(") {
            let inner = self.read()?;
            self.blanks();
            return self.eat(")").then_some(inner);
        }
        for quote in ["'", "\""] {
            if self.eat(quote) {
                let length = self.rest().find(quote)?;
                self.at += length + quote.len();
                return Some(assumed(builtin("string", self.span_from(from))));
            }
        }
        let word = self.word()?;
        if word.starts_with(|letter: char| letter.is_ascii_digit() || letter == '-') {
            let name = if word.contains('.') { "float" } else { "int" };
            return Some(assumed(builtin(name, self.span_from(from))));
        }
        match known(word) {
            Known::Plain(name) => {
                self.skip_arguments()?;
                Some(assumed(builtin(name, self.span_from(from))))
            }
            Known::Null => Some(assumed(null(self.span_from(from)))),
            Known::Collection(name) => self.collection(name, from),
            Known::Callable if word.contains(['C', '\\']) && !self.rest().starts_with('(') => {
                Some(self.name(word, from))
            }
            Known::Callable => self.callable(from),
            Known::Name => self.class(word, from),
        }
    }

    fn collection(&mut self, name: &str, from: usize) -> Option<Term> {
        if !self.rest().starts_with('<') {
            self.skip_arguments()?;
            return Some(assumed(builtin(name, self.span_from(from))));
        }
        let element = self.arguments()?.pop()?;
        Some(self.list_of(element, from))
    }

    fn callable(&mut self, from: usize) -> Option<Term> {
        if !self.rest().starts_with('(') {
            return Some(assumed(builtin("callable", self.span_from(from))));
        }
        self.skip_arguments()?;
        let result = if self.eat(":") {
            self.read()?
        } else {
            unknown(self.span_from(from))
        };
        Some(function(result, self.span_from(from), Origin::Assumed))
    }

    fn class(&mut self, word: &'t str, from: usize) -> Option<Term> {
        if self.eat("::") {
            // The type of a constant, or of any of those that a pattern names.
            self.word();
            self.eat("*");
            return Some(unknown(self.span_from(from)));
        }
        let mut own = self.name(word, from);
        if self.rest().starts_with('<') {
            let given = self.arguments()?;
            if let TermKind::Named { arguments, .. } = &mut own.kind {
                *arguments = given;
            }
            own = Term::new(own.kind, own.at, own.origin);
        }
        Some(own)
    }

    fn name(&mut self, word: &'t str, from: usize) -> Term {
        self.names.push(word);
        assumed((self.meaning)(word, self.span_from(from)))
    }

    fn arguments(&mut self) -> Option<Vec<Term>> {
        if !self.eat("<") {
            return None;
        }
        let mut found = Vec::new();
        loop {
            found.push(self.read()?);
            self.blanks();
            let goes_on = self.eat(",");
            self.blanks();
            if self.eat(">") {
                return Some(found);
            }
            if !goes_on {
                return None;
            }
        }
    }

    /// Passes what stands between brackets, if it does here.
    fn skip_arguments(&mut self) -> Option<()> {
        if !self.rest().starts_with(['<', '(', '{']) {
            return Some(());
        }
        let mut open = 0_usize;
        for (at, letter) in self.rest().char_indices() {
            match letter {
                '<' | '(' | '{' => open += 1,
                '>' | ')' | '}' => open -= 1,
                _ => {}
            }
            if open == 0 {
                self.at += at + letter.len_utf8();
                return Some(());
            }
        }
        None
    }

    fn rest(&self) -> &'t str {
        self.text.get(self.at..).unwrap_or_default()
    }

    fn eat(&mut self, mark: &str) -> bool {
        let is_here = self.rest().starts_with(mark);
        if is_here {
            self.at += mark.len();
        }
        is_here
    }

    /// Whether another part of the type follows behind a mark. `&` before a variable is none.
    fn goes_on_with(&mut self, mark: &str) -> bool {
        let before = self.at;
        self.blanks();
        if self.eat(mark) {
            self.blanks();
            let rest = self.rest();
            let is_variable = rest.starts_with('$') && !rest.starts_with("$this");
            if !is_variable && !rest.starts_with("...") {
                return true;
            }
        }
        self.at = before;
        false
    }

    /// Passes spaces, and the star that begins a line of the comment.
    fn blanks(&mut self) {
        let rest = self.rest();
        let mut is_begin_of_line = false;
        let end = rest.char_indices().find(|(_, letter)| {
            let is_blank = letter.is_whitespace() || (is_begin_of_line && *letter == '*');
            is_begin_of_line = *letter == '\n' || (is_begin_of_line && letter.is_whitespace());
            !is_blank
        });
        self.at += end.map_or(rest.len(), |(at, _)| at);
    }

    fn word(&mut self) -> Option<&'t str> {
        let rest = self.rest();
        let ends = |letter: char| {
            letter.is_ascii() && !letter.is_ascii_alphanumeric() && !"_\\-$.".contains(letter)
        };
        let mut length = rest.find(ends).unwrap_or(rest.len());
        // The dots before a variable are no part of the name before them.
        if let Some(dots) = rest.find("...") {
            length = length.min(dots);
        }
        let word = rest.get(..length).filter(|word| !word.is_empty())?;
        self.last = self.at;
        self.at += length;
        Some(word)
    }

    fn span_from(&self, from: usize) -> Span {
        self.source.between(self.start + from, self.start + self.at)
    }
}

/// Reads a word that the language or the tools give a meaning of their own.
fn known(word: &str) -> Known {
    let word = word.trim_start_matches('\\').to_ascii_lowercase();
    match word.as_str() {
        "array" | "non-empty-array" | "associative-array" => Known::Collection("array"),
        "list" | "non-empty-list" => Known::Collection("array"),
        "iterable" => Known::Collection("iterable"),
        "callable" | "pure-callable" | "closure" => Known::Callable,
        "null" => Known::Null,
        "int" | "integer" => Known::Plain("int"),
        "float" | "double" => Known::Plain("float"),
        "bool" | "boolean" => Known::Plain("bool"),
        "true" => Known::Plain("true"),
        "false" => Known::Plain("false"),
        "string" => Known::Plain("string"),
        "object" => Known::Plain("object"),
        "void" => Known::Plain("void"),
        "never" | "never-return" | "never-returns" | "no-return" => Known::Plain("never"),
        "mixed" | "resource" | "scalar" | "numeric" | "array-key" | "key-of" | "value-of" => {
            Known::Plain("mixed")
        }
        word if word.ends_with("-string") => Known::Plain("string"),
        word if word.ends_with("-int") || word.starts_with("int-") => Known::Plain("int"),
        _ => Known::Name,
    }
}
