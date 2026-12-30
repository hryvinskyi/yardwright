//! What a question in plain words names.

use yw_code_model::names::RelativePath;
use yw_code_model::place::Place;

use crate::error::EngineError;
use crate::function_words::is_function_word;

/// The longest question, in characters.
const MOST_CHARACTERS: usize = 2000;

/// The most names and addresses of one question. Plain words that name definitions count as well.
pub(crate) const MOST_NAMES: usize = 16;

/// What separates the segments of a name in the languages that are read.
const JOINTS: [&str; 4] = ["::", "->", ".", "\\"];

/// A question about definitions, in any natural language, with what in it is an address or a name.
///
/// Most words around the names are known only by this, that nothing is declared by them. Those that
/// hold an English sentence together are left out, as declarations have such names too.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    text: String,
    /// What can be nothing but an address or a name, in the order of the text, each once.
    pub(crate) terms: Vec<Term>,
    /// The other words, in the order of the text, each once. Words that only hold a sentence together
    /// are among them when the question has nothing else.
    pub(crate) words: Vec<String>,
}

/// An address or a name in a question.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Term {
    /// `path:line:column`.
    Place {
        path: RelativePath,
        place: Place,
    },
    /// `path#qualified`.
    Definition {
        path: RelativePath,
        qualified: String,
        is_called: bool,
    },
    Name(Name),
}

/// A name, as much of it as the question gives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Name {
    /// What stands before the name itself, the outermost first.
    pub qualifier: Vec<String>,
    pub name: String,
    /// Whether `()` stands behind it, so that only what is called can be meant.
    pub is_called: bool,
    /// Whether `*` stands behind it, so that it is only the beginning of the names that are meant.
    pub is_beginning: bool,
}

/// A run of characters between spaces.
#[derive(Default)]
struct Word {
    text: String,
    is_quoted: bool,
    is_called: bool,
}

enum Read {
    Term(Term),
    /// A word that may be a name as well as a word of the language.
    Plain(String),
    /// Nothing that can be a name; the words in it.
    Words(Vec<String>),
}

impl Question {
    /// Reads a question.
    ///
    /// # Errors
    /// [`EngineError`] names the limit that the question goes beyond, or says that there is no word
    /// in it.
    pub fn parse(text: &str) -> Result<Self, EngineError> {
        let text = text.trim();
        if text.chars().count() > MOST_CHARACTERS {
            return Err(EngineError::QuestionTooLong {
                most: MOST_CHARACTERS,
            });
        }
        let mut question = Self {
            text: text.to_owned(),
            terms: Vec::new(),
            words: Vec::new(),
        };
        for word in split(text) {
            match read(&word) {
                Read::Term(term) => {
                    if !question.terms.contains(&term) {
                        question.terms.push(term);
                    }
                }
                Read::Plain(word) => question.add_word(word),
                Read::Words(words) => {
                    for word in words {
                        question.add_word(word);
                    }
                }
            }
        }
        if question.terms.len() > MOST_NAMES {
            return Err(EngineError::TooManyNames { most: MOST_NAMES });
        }
        if question.terms.is_empty() && question.words.is_empty() {
            return Err(EngineError::EmptyQuestion);
        }
        question.leave_out_function_words();
        Ok(question)
    }

    /// The question as it was asked.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Whether nothing in it can only be an address or a name, so that it has words and no more.
    pub fn is_in_words(&self) -> bool {
        self.terms.is_empty()
    }

    fn leave_out_function_words(&mut self) {
        let says_something = |word: &String| !is_function_word(word);
        if !self.terms.is_empty() || self.words.iter().any(says_something) {
            self.words.retain(says_something);
        }
    }

    fn add_word(&mut self, word: String) {
        if !self.words.contains(&word) {
            self.words.push(word);
        }
    }
}

impl Term {
    /// The term as the question has it.
    pub fn told(&self) -> String {
        match self {
            Self::Place { path, place } => format!("{path}:{}:{}", place.line, place.column),
            Self::Definition {
                path, qualified, ..
            } => format!("{path}#{qualified}"),
            Self::Name(name) => {
                let mut told = name.qualifier.join("::");
                if !told.is_empty() {
                    told.push_str("::");
                }
                told.push_str(&name.name);
                told
            }
        }
    }

    /// The last segment, which is the name of a declaration; none for a place.
    pub fn own_name(&self) -> Option<&str> {
        match self {
            Self::Place { .. } => None,
            Self::Definition { qualified, .. } => Some(
                qualified
                    .rsplit_once("::")
                    .map_or(qualified, |(_, name)| name),
            ),
            Self::Name(name) => Some(&name.name),
        }
    }
}

impl Name {
    pub fn plain(name: &str) -> Self {
        Self {
            qualifier: Vec::new(),
            name: name.to_owned(),
            is_called: false,
            is_beginning: false,
        }
    }
}

/// The words of a text. What stands between backticks is one, and `<Type as Trait>` stays whole.
/// The bracket of a call ends the name before it.
fn split(text: &str) -> Vec<Word> {
    let mut words = Vec::new();
    let mut word = Word::default();
    let mut rest = text;
    while let Some(next) = rest.chars().next() {
        let behind = rest.strip_prefix(next).unwrap_or_default();
        if next == '`'
            && let Some((quoted, after)) = behind.split_once('`')
        {
            words.push(std::mem::take(&mut word));
            let (name, is_called) = match quoted.trim().split_once('(') {
                Some((name, _)) => (name, true),
                None => (quoted.trim(), false),
            };
            words.push(Word {
                text: name.to_owned(),
                is_quoted: true,
                is_called,
            });
            rest = after;
            continue;
        }
        if next == '<'
            && let Some((inside, after)) = behind.split_once('>')
            && is_block(inside)
        {
            word.text.push('<');
            word.text.push_str(inside);
            word.text.push('>');
            rest = after;
            continue;
        }
        let ends_a_name = |word: &Word| {
            let last = word.text.chars().next_back();
            last.is_some_and(|last| is_of_a_name(last) || last == '>')
        };
        if next == '(' && ends_a_name(&word) {
            word.is_called = true;
        }
        if next.is_whitespace() || matches!(next, '(' | ')' | ',' | ';' | '`' | '"') {
            words.push(std::mem::take(&mut word));
        } else {
            word.text.push(next);
        }
        rest = behind;
    }
    words.push(word);
    words.retain(|word| !word.text.is_empty());
    words
}

fn read(word: &Word) -> Read {
    let begins = |letter: char| is_of_a_name(letter) || letter == '<';
    let ends = |letter: char| is_of_a_name(letter) || matches!(letter, '>' | '*');
    let text = word
        .text
        .trim_start_matches(|letter| !begins(letter))
        .trim_end_matches(|letter| !ends(letter));
    // The name of a directory may begin with a dot.
    let whole = word
        .text
        .trim_start_matches(|letter| !begins(letter) && letter != '.')
        .trim_end_matches(|letter| !ends(letter));
    if let Some(term) = address(whole, word.is_called) {
        return Read::Term(term);
    }
    let (text, is_beginning) = match text.strip_suffix('*') {
        Some(name) if !word.text.starts_with('*') => (name, true),
        _ => (text.trim_end_matches('*'), false),
    };
    let Some(mut segments) = segments(text) else {
        let words = text.split(|letter: char| !letter.is_alphanumeric());
        let words = words.filter(|word| !word.is_empty());
        return Read::Words(words.map(str::to_owned).collect());
    };
    let Some(name) = segments.pop() else {
        return Read::Words(Vec::new());
    };
    let is_name = !segments.is_empty()
        || word.is_quoted
        || word.is_called
        || is_beginning
        || looks_like_code(&name);
    if !is_name {
        return Read::Plain(name);
    }
    Read::Term(Term::Name(Name {
        qualifier: segments,
        name,
        is_called: word.is_called,
        is_beginning,
    }))
}

/// `path:line:column` or `path#qualified`.
fn address(text: &str, is_called: bool) -> Option<Term> {
    let path = |text: &str| RelativePath::parse(text.trim_start_matches("./")).ok();
    if let Some((at, qualified)) = text.split_once('#') {
        return Some(Term::Definition {
            path: path(at)?,
            qualified: Some(qualified.to_owned()).filter(|name| !name.is_empty())?,
            is_called,
        });
    }
    let (rest, column) = text.rsplit_once(':')?;
    let (at, line) = rest.rsplit_once(':')?;
    Some(Term::Place {
        path: path(at)?,
        place: Place {
            line: line.parse().ok()?,
            column: column.parse().ok()?,
        },
    })
}

/// The segments of a name; none when the text is no name.
fn segments(text: &str) -> Option<Vec<String>> {
    let mut segments = Vec::new();
    let mut rest = text;
    loop {
        let (segment, after) = match rest.strip_prefix('<').and_then(|rest| rest.split_once('>')) {
            Some((inside, after)) if is_block(inside) => (format!("<{inside}>"), after),
            Some(_) => return None,
            None => {
                let end = rest.find(|letter| !is_of_a_name(letter));
                let (name, after) = rest.split_at_checked(end.unwrap_or(rest.len()))?;
                let first = name.chars().next()?;
                if first.is_numeric() {
                    return None;
                }
                (name.to_owned(), after)
            }
        };
        segments.push(segment);
        if after.is_empty() {
            return Some(segments);
        }
        rest = JOINTS.iter().find_map(|joint| after.strip_prefix(joint))?;
    }
}

/// Whether this is what stands between the brackets of `<Type as Trait>`.
fn is_block(inside: &str) -> bool {
    inside.split_once(" as ").is_some_and(|(of, contract)| {
        !of.is_empty() && !contract.is_empty() && !inside.contains(['<', '`'])
    })
}

fn is_of_a_name(letter: char) -> bool {
    letter.is_alphanumeric() || letter == '_'
}

/// Whether a word has a form that words of a language do not have.
fn looks_like_code(word: &str) -> bool {
    word.contains('_')
        || (word.chars().skip(1).any(char::is_uppercase) && word.chars().any(char::is_lowercase))
}
