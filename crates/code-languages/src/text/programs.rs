//! What a name that speaks of a secret is given in a program. Most uses of such a name give it nothing, so
//! that the line is left out only from a sign that gives something, or from the first quoted text behind the
//! name.

use super::carried::{
    Braces, Carried, Reading, Until, begins_comment, behind_quote, is_of_value, is_statement,
    may_go_on, operator, quote_at,
};
use super::kinds::Kind;
use super::lines::comment;
use super::names::{speaks_of_a_secret, split_name};

/// A value that may go on in the next line.
pub(super) struct Open {
    until: Option<Until>,
    brackets: usize,
    reading: Reading,
    /// Whether the sign `=` stood before the value.
    is_given: bool,
    next: Next,
}

/// Which line behind the value is of it too.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Next {
    None,
    Any,
    /// One that begins with a quoted text.
    Quoted,
    /// One that begins with a quoted text or with the sign that joins it.
    Joined,
}

/// What comes of the next line.
pub(super) enum Step {
    /// It is of the value.
    Of(Open),
    /// It is empty or a comment, and the value may go on behind it.
    Beside(Open),
    Over,
}

/// By what a line gives something to a name.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Given {
    /// The sign `=`.
    Equal,
    /// The sign `:`, which stands before a type and in other places too.
    Colon,
    /// A quoted text somewhere behind the name.
    Quote,
}

/// A bracket that a line opened.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Bracket {
    OfValue,
    /// That of a body, as of a function.
    OfBody,
}

/// What a line gives to the names in it.
pub(super) struct Read<'l> {
    /// The line up to what is given, and what is open behind the line.
    pub(super) cut: Option<(&'l str, Open)>,
    /// How many brackets behind a name are open at the end of a line that gives nothing. What a call is
    /// given may stand in the lines below.
    pub(super) waiting: usize,
}

/// A line that is read from the left to the right.
struct Line<'l> {
    whole: &'l str,
    rest: &'l str,
    last: Option<char>,
    brackets: Vec<Bracket>,
    /// How many brackets were open at the names that can still be given something by a sign, the least
    /// first and each number once.
    names: Vec<usize>,
    /// The part of the line since the last brace or the end of the last statement.
    statement: &'l str,
    /// Whether a quoted text is given to a name.
    is_named: bool,
    /// The quoted text around the present place, and whether it has a name in it.
    quote: Option<(&'static str, bool)>,
    is_comment: bool,
}

/// Reads a line behind one that left so many brackets open.
pub(super) fn read(line: &str, waiting: usize) -> Read<'_> {
    let mut reader = Line {
        whole: line,
        rest: line,
        last: None,
        brackets: vec![Bracket::OfValue; waiting],
        names: if waiting > 0 { vec![0] } else { Vec::new() },
        statement: line,
        is_named: waiting > 0,
        quote: None,
        is_comment: false,
    };
    while let Some(letter) = reader.rest.chars().next() {
        if let Some(cut) = reader.step(letter) {
            return Read {
                cut: Some(cut),
                waiting: 0,
            };
        }
    }
    if reader.is_named_text_first() {
        let next = Open {
            next: Next::Quoted,
            ..Open::nothing()
        };
        return Read {
            cut: Some((line, next)),
            waiting: 0,
        };
    }
    let behind = reader.behind_name();
    let waiting = if behind.contains(&Bracket::OfBody) {
        0
    } else {
        behind.len()
    };
    Read { cut: None, waiting }
}

impl<'l> Line<'l> {
    /// Reads one name or one sign, and gives the cut when something is given there.
    fn step(&mut self, letter: char) -> Option<(&'l str, Open)> {
        let (name, _) = split_name(self.rest, &['_']);
        if !name.is_empty() {
            if speaks_of_a_secret(name) {
                if self.names.last() != Some(&self.brackets.len()) {
                    self.names.push(self.brackets.len());
                }
                self.is_named = true;
                if let Some((_, is_named)) = &mut self.quote {
                    *is_named = true;
                }
            }
            self.pass(name.len());
            return None;
        }
        if letter == '\\' {
            let next = self.rest.chars().nth(1).map_or(0, char::len_utf8);
            self.pass(letter.len_utf8() + next);
            return None;
        }
        if let Some((quote, is_named)) = self.quote {
            if self.rest.starts_with(quote) {
                self.quote = None;
                self.pass(quote.len());
                return None;
            }
            return self.sign(letter, is_named);
        }
        if !self.is_comment && begins_comment(self.rest, self.last, Kind::Program) {
            self.is_comment = true;
        }
        let quote = quote_at(self.rest, self.last, Kind::Program).filter(|(quote, quoted)| {
            may_go_on(quote, Kind::Program) || behind_quote(quoted, quote).is_some()
        });
        if let Some((quote, _)) = quote {
            if self.is_named {
                return Some(self.cut(Given::Quote, self.rest));
            }
            self.quote = Some((quote, false));
            self.pass(quote.len());
            return None;
        }
        if !self.is_comment {
            self.bracket(letter);
        }
        let is_at_name = self.names.last() == Some(&self.brackets.len());
        self.sign(letter, is_at_name)
    }

    fn bracket(&mut self, letter: char) {
        match letter {
            '(' | '[' => self.brackets.push(Bracket::OfValue),
            '{' => {
                let before = self.before();
                let is_value =
                    is_of_value(before, None, Braces::OfValues) && !is_statement(self.statement());
                self.statement = self.rest;
                self.brackets.push(if is_value {
                    Bracket::OfValue
                } else {
                    Bracket::OfBody
                });
            }
            ')' | ']' | '}' => {
                self.brackets.pop();
                self.leave(self.brackets.len());
                if letter == '}' {
                    self.statement = self.rest;
                }
            }
            // The statement of the name is over.
            ';' => {
                if let Some(outside) = self.brackets.len().checked_sub(1) {
                    self.leave(outside);
                } else {
                    self.names.clear();
                }
                self.is_named &= !self.names.is_empty();
                self.statement = self.rest;
            }
            _ => {}
        }
    }

    /// Forgets the names that have more brackets around them than these.
    fn leave(&mut self, brackets: usize) {
        while self.names.last().is_some_and(|at| *at > brackets) {
            self.names.pop();
        }
    }

    /// Passes the sign that stands here, or cuts the line when it gives something.
    fn sign(&mut self, letter: char, gives: bool) -> Option<(&'l str, Open)> {
        if let Some(sign) = operator(self.rest) {
            self.pass(sign.len());
            return None;
        }
        let given = match letter {
            ':' if self.rest.starts_with(":=") => Given::Equal,
            ':' => Given::Colon,
            '=' => Given::Equal,
            _ => {
                self.pass(letter.len_utf8());
                return None;
            }
        };
        if !gives {
            self.pass(letter.len_utf8());
            return None;
        }
        let value = self.rest.strip_prefix(":=");
        let value = value.or_else(|| self.rest.strip_prefix([':', '=']));
        Some(self.cut(given, value.unwrap_or_default()))
    }

    fn cut(&self, given: Given, value: &'l str) -> (&'l str, Open) {
        let before = self.before();
        if self.is_comment {
            return (before, Open::nothing());
        }
        let brackets = self.behind_name();
        let body = brackets.iter().rposition(|one| *one == Bracket::OfBody);
        let behind_body = brackets.len() - body.map_or(0, |at| at + 1);
        let is_statement = is_statement(self.statement());
        let Some((quote, _)) = self.quote else {
            let open = match given {
                Given::Quote => Open::of(is_statement, value, self.last, given, behind_body),
                Given::Equal | Given::Colon => Open::behind_sign(is_statement, value, given),
            };
            return (before, open);
        };
        // The sign stands inside a quoted text, which ends before the rest is read.
        let open = match behind_quote(value, quote) {
            Some(behind) => {
                let last = quote.chars().next();
                Open::of(is_statement, behind, last, Given::Quote, behind_body)
            }
            None if may_go_on(quote, Kind::Program) => Open {
                until: Some(Until::Quote(quote)),
                brackets: behind_body,
                ..Open::nothing()
            },
            None => Open::nothing(),
        };
        (before, open)
    }

    /// Whether the line ends behind a quoted text with a name in it and a comma, as when a call is given
    /// first the name and then the value.
    fn is_named_text_first(&self) -> bool {
        let is_first = || {
            let text = self.whole.trim_end().strip_suffix(',');
            text.is_some_and(|text| text.ends_with(['"', '\'', '`']))
        };
        // Any other quoted text behind the name would have been given to it.
        !self.is_comment && self.names.last() == Some(&self.brackets.len()) && is_first()
    }

    /// The brackets that were opened behind the first name that can still be given something.
    fn behind_name(&self) -> &[Bracket] {
        let first = self.names.first();
        first
            .and_then(|at| self.brackets.get(*at..))
            .unwrap_or_default()
    }

    /// The present statement up to the present place.
    fn statement(&self) -> &'l str {
        let end = self.statement.len().saturating_sub(self.rest.len());
        let parts = self.statement.split_at_checked(end);
        parts.map_or("", |(before, _)| before)
    }

    /// The line up to the present place.
    fn before(&self) -> &'l str {
        let end = self.whole.len().saturating_sub(self.rest.len());
        let parts = self.whole.split_at_checked(end);
        parts.map_or(self.whole, |(before, _)| before)
    }

    fn pass(&mut self, length: usize) {
        let (passed, rest) = self
            .rest
            .split_at_checked(length)
            .unwrap_or((self.rest, ""));
        self.last = passed.chars().next_back();
        self.rest = rest;
    }
}

impl Open {
    const fn nothing() -> Self {
        Self::of_key(None)
    }

    /// What is open behind a private key that ends as this says.
    pub(super) const fn of_key(until: Option<Until>) -> Self {
        Self {
            until,
            brackets: 0,
            reading: Reading {
                kind: Kind::Program,
                braces: Braces::OfValues,
                ends_at_comma: true,
            },
            is_given: false,
            next: Next::None,
        }
    }

    /// What is open behind a value that stands behind a sign, in a line of a statement or in another.
    pub(super) fn behind_sign(is_statement: bool, value: &str, given: Given) -> Self {
        let last = match given {
            Given::Equal => '=',
            Given::Colon | Given::Quote => ':',
        };
        Self::of(is_statement, value, Some(last), given, 0)
    }

    fn of(
        is_statement: bool,
        value: &str,
        last: Option<char>,
        given: Given,
        brackets: usize,
    ) -> Self {
        let braces = match (given, is_statement) {
            (Given::Equal, false) => Braces::All,
            (Given::Equal, true) => Braces::OfTypes,
            (Given::Colon | Given::Quote, false) => Braces::OfValues,
            (Given::Colon | Given::Quote, true) => Braces::None,
        };
        let reading = Reading {
            kind: Kind::Program,
            braces,
            ends_at_comma: given != Given::Equal,
        };
        let carried = reading.read(value, last, brackets);
        let is_given = given == Given::Equal || carried.is_given;
        let next = match carried.text {
            // The value stands in the next line.
            Some("") if is_given => Next::Any,
            Some("") if is_statement => Next::None,
            Some("") => Next::Quoted,
            _ if is_statement => Next::None,
            text => Next::behind(text, is_given),
        };
        Self {
            until: carried.until,
            brackets: carried.brackets,
            reading,
            is_given,
            next,
        }
    }

    /// Takes the next line.
    pub(super) fn take(self, line: &str) -> Step {
        if self.until.is_none() && self.brackets == 0 {
            if self.next == Next::None {
                return Step::Over;
            }
            if line.trim().is_empty() || comment(line, Kind::Program).is_some() {
                return Step::Beside(self);
            }
            if !self.next.is(line.trim_start()) {
                return Step::Over;
            }
        }
        let Carried {
            until,
            brackets,
            text,
            is_given,
        } = self.reading.go_on(line, self.until, self.brackets);
        let is_given = self.is_given || is_given;
        Step::Of(Self {
            until,
            brackets,
            is_given,
            next: Next::behind(text, is_given),
            ..self
        })
    }
}

impl Next {
    /// What may follow a line of a value whose text ends so.
    fn behind(text: Option<&str>, is_given: bool) -> Self {
        let Some(text) = text else {
            return Self::None;
        };
        let last = text.chars().next_back();
        let is_open = text.ends_with("..")
            || last.is_some_and(|last| matches!(last, '=' | '+' | '?' | '|' | '&'))
            || is_given && last == Some(':');
        match last {
            _ if is_open => Self::Any,
            Some(',') if is_given => Self::Quoted,
            Some(',') => Self::None,
            Some(_) | None => Self::Joined,
        }
    }

    fn is(self, line: &str) -> bool {
        let is_quoted = || line.starts_with(['"', '\'', '`']);
        match self {
            Self::None => false,
            Self::Any => true,
            Self::Quoted => is_quoted(),
            Self::Joined => {
                let is_choice = line.starts_with(['?', ':']) && !line.starts_with("::");
                is_quoted() || is_choice || line.starts_with('+') || line.starts_with("..")
            }
        }
    }
}
