//! Types as comments write them.

use yw_code_model::place::Span;
use yw_code_model::terms::{DEEPEST_TERM, Term, TermKind};

use super::{Meaning, Written};
use crate::parts::comments::{Cursor, Tag};
use crate::parts::source::Source;
use crate::typescript::terms::{
    array_of, assumed, assumed_function, builtin, null, of_library, or_null, stated, tuple, union,
    unknown,
};

/// How deep types may lie in each other. What lies deeper would be kept by no type.
const DEEPEST: usize = DEEPEST_TERM;

/// Reads the text behind a tag from its beginning.
pub(super) struct Types<'t, 'm> {
    pub(super) cursor: Cursor<'t>,
    depth: usize,
    source: &'m Source<'t>,
    meaning: &'m Meaning<'m>,
    /// The names of types that were read.
    pub(super) names: Vec<&'t str>,
}

impl<'t, 'm> Types<'t, 'm> {
    pub(super) fn new(tag: &Tag<'t>, source: &'m Source<'t>, meaning: &'m Meaning<'m>) -> Self {
        Self {
            cursor: Cursor::new(tag.text, tag.start),
            depth: 0,
            source,
            meaning,
            names: Vec::new(),
        }
    }

    /// The type between the braces that stand here, and goes behind them. None when there are none or
    /// what is between them is not understood.
    pub(super) fn between_braces(&mut self) -> Option<Term> {
        self.cursor.blanks();
        let mut behind = self.cursor;
        behind.skip_brackets()?;
        if !self.cursor.eat("{") {
            return None;
        }
        let term = self.read();
        self.cursor.blanks();
        let is_whole = self.cursor.eat("}") && self.cursor.at == behind.at;
        self.cursor = behind;
        term.filter(|_| is_whole)
    }

    fn read(&mut self) -> Option<Term> {
        if self.depth == DEEPEST {
            return None;
        }
        self.depth += 1;
        let read = self.either();
        self.depth -= 1;
        read
    }

    fn either(&mut self) -> Option<Term> {
        self.cursor.blanks();
        let from = self.cursor.at;
        self.goes_on_with("|");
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
        self.cursor.blanks();
        let from = self.cursor.at;
        let mut own = self.marked()?;
        while self.goes_on_with("&") {
            let kept = Box::new(self.marked()?);
            let term = Box::new(own);
            own = assumed(stated(TermKind::Only { term, kept }, self.span_from(from)));
        }
        Some(own)
    }

    /// A type with the signs that say whether it may be `null`, be left out, or be there many times.
    fn marked(&mut self) -> Option<Term> {
        self.cursor.blanks();
        let from = self.cursor.at;
        let is_many = self.cursor.eat("...");
        let mut may_miss = self.cursor.eat("?");
        self.cursor.eat("!");
        let mut own = self.single()?;
        while self.cursor.eat("[]") {
            own = assumed(array_of(own, self.span_from(from)));
        }
        may_miss |= self.cursor.eat("=");
        let at = self.span_from(from);
        if is_many {
            own = assumed(array_of(own, at));
        }
        if may_miss {
            own = assumed(or_null(own, assumed(null(at)), at));
        }
        Some(own)
    }

    fn single(&mut self) -> Option<Term> {
        self.cursor.blanks();
        let from = self.cursor.at;
        let rest = self.cursor.rest();
        match rest.chars().next()? {
            '(' => self.between_brackets(from),
            '{' => {
                self.cursor.skip_brackets()?;
                Some(assumed(builtin("object", self.span_from(from))))
            }
            '[' => {
                self.cursor.eat("[");
                let own = self.list("]")?;
                Some(assumed(tuple(own, self.span_from(from))))
            }
            '*' => {
                self.cursor.eat("*");
                Some(unknown(self.span_from(from)))
            }
            quote @ ('\'' | '"') => {
                self.quoted(quote)?;
                Some(assumed(builtin("string", self.span_from(from))))
            }
            letter if letter.is_ascii_digit() || letter == '-' => {
                self.cursor.eat("-");
                self.word()?;
                Some(assumed(builtin("number", self.span_from(from))))
            }
            _ => self.named(from),
        }
    }

    /// `(A | B)` and `(a: A) => B`.
    fn between_brackets(&mut self, from: usize) -> Option<Term> {
        let mut behind = self.cursor;
        behind.skip_brackets()?;
        behind.blanks();
        if behind.eat("=>") {
            self.cursor = behind;
            let result = self.read()?;
            return Some(assumed_function(result, self.span_from(from)));
        }
        self.cursor.eat("(");
        let inner = self.read()?;
        self.cursor.blanks();
        self.cursor.eat(")").then_some(inner)
    }

    fn named(&mut self, from: usize) -> Option<Term> {
        let word = self.word()?;
        match word {
            "function" if self.cursor.rest().starts_with('(') => {
                self.cursor.skip_brackets()?;
                let result = if self.cursor.eat(":") {
                    self.read()?
                } else {
                    unknown(self.span_from(from))
                };
                return Some(assumed_function(result, self.span_from(from)));
            }
            "import" if self.cursor.rest().starts_with('(') => return self.of_module(from),
            // What the type of a value is, no comment says by itself.
            "typeof" | "keyof" => {
                self.cursor.blanks();
                self.word()?;
                return Some(unknown(self.span_from(from)));
            }
            _ => {}
        }
        let at = self.span_from(from);
        let of_language = match word {
            "string" | "String" => Some(builtin("string", at)),
            "number" | "Number" => Some(builtin("number", at)),
            "boolean" | "Boolean" => Some(builtin("boolean", at)),
            "symbol" | "bigint" | "true" | "false" | "never" => Some(builtin(word, at)),
            "object" | "Object" => Some(builtin("object", at)),
            "null" | "undefined" | "void" => Some(null(at)),
            "any" | "unknown" | "function" | "Function" => Some(unknown(at)),
            _ => None,
        };
        let given = if self.cursor.eat("<") {
            self.list(">")?
        } else {
            Vec::new()
        };
        if let Some(term) = of_language {
            return Some(assumed(term));
        }
        self.names.push(word);
        let own = (self.meaning)(Written::Plain(word), at);
        Some(self.with_arguments(own, given, from))
    }

    /// `import('./store').Store`.
    fn of_module(&mut self, from: usize) -> Option<Term> {
        self.cursor.eat("(");
        self.cursor.blanks();
        let quote = self.cursor.rest().chars().next()?;
        let module = self.quoted(quote)?;
        self.cursor.blanks();
        if !self.cursor.eat(")") {
            return None;
        }
        if !self.cursor.eat(".") {
            return Some(unknown(self.span_from(from)));
        }
        let name = self.word()?;
        self.names.push(name);
        let given = if self.cursor.eat("<") {
            self.list(">")?
        } else {
            Vec::new()
        };
        let own = (self.meaning)(Written::Of(module, name), self.span_from(from));
        Some(self.with_arguments(own, given, from))
    }

    fn with_arguments(&self, own: Term, given: Vec<Term>, from: usize) -> Term {
        if given.is_empty() {
            return assumed(own);
        }
        let TermKind::Named { path, .. } = own.kind else {
            return assumed(own);
        };
        let at = self.span_from(from);
        let of_library = if path.candidates.is_empty() {
            of_library(&path.written, &given, at)
        } else {
            None
        };
        assumed(of_library.unwrap_or_else(|| {
            let arguments = given;
            stated(TermKind::Named { path, arguments }, at)
        }))
    }

    /// Types with commas between them, up to a mark that ends them.
    fn list(&mut self, end: &str) -> Option<Vec<Term>> {
        let mut found = Vec::new();
        loop {
            found.push(self.read()?);
            self.cursor.blanks();
            let goes_on = self.cursor.eat(",");
            self.cursor.blanks();
            if self.cursor.eat(end) {
                return Some(found);
            }
            if !goes_on {
                return None;
            }
        }
    }

    fn quoted(&mut self, quote: char) -> Option<&'t str> {
        let rest = self.cursor.rest().strip_prefix(quote)?;
        let (inner, _) = rest.split_once(quote)?;
        self.cursor.at += inner.len() + 2 * quote.len_utf8();
        Some(inner)
    }

    fn word(&mut self) -> Option<&'t str> {
        let rest = self.cursor.rest();
        let ends = |letter: char| !letter.is_alphanumeric() && !"_$.".contains(letter);
        let length = rest.find(ends).unwrap_or(rest.len());
        let word = self.cursor.take(length)?;
        // `Array.<Store>` is another way to write `Array<Store>`.
        let word = word.strip_suffix('.').unwrap_or(word);
        (!word.is_empty()).then_some(word)
    }

    fn goes_on_with(&mut self, mark: &str) -> bool {
        let before = self.cursor.at;
        self.cursor.blanks();
        if self.cursor.eat(mark) {
            return true;
        }
        self.cursor.at = before;
        false
    }

    fn span_from(&self, from: usize) -> Span {
        self.cursor.span_from(from, self.source)
    }
}
