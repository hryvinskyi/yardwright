//! Reads an example: the files of a small repository, the marks on their lines and what is asked of
//! declarations.

use std::path::Path;

/// One example.
pub struct Example {
    pub name: String,
    pub files: Vec<ExampleFile>,
    pub marks: Vec<Mark>,
    pub answers: Vec<Asked>,
}

pub struct ExampleFile {
    pub path: String,
    pub text: String,
}

/// What one line says of one name on the line of code above it.
pub struct Mark {
    /// The file.
    pub path: String,
    /// The line in the file, from one.
    pub line: u32,
    /// The byte in the file at which the name starts.
    pub offset: u32,
    /// The mark as it is written.
    pub written: String,
    pub expected: Expected,
}

pub enum Expected {
    /// The name leads to this declaration.
    Leads(Relation, Named),
    /// The place leaves this gap.
    Gap(String),
    /// The value has these types there.
    Types(Vec<String>),
    /// The name leads to nothing in the repository.
    Nowhere,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Relation {
    Calls,
    MayCall,
    References,
}

/// A declaration by its file and its qualified name.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Named {
    pub path: String,
    pub qualified: String,
    /// Whether the function is meant where a field has the same name.
    pub callable: bool,
}

/// What is asked of a declaration or of a name, and not of a line.
pub enum Asked {
    /// The implementations of a declaration, each with whether it is there for tests.
    Implementations(Named, Vec<(bool, Named)>),
    /// The declarations that a bare name leaves to choose from.
    Ambiguous(String, Vec<Named>),
    /// The extension of a file that no language reads.
    Unknown(String),
}

impl Named {
    fn read(text: &str) -> Self {
        let (path, qualified) = text
            .trim()
            .split_once('#')
            .unwrap_or_else(|| panic!("{text:?} names no declaration"));
        Self {
            path: path.to_owned(),
            qualified: qualified.trim_end_matches("()").to_owned(),
            callable: qualified.ends_with("()"),
        }
    }
}

impl Example {
    pub fn read(file: &Path) -> Self {
        let name = file.file_stem().unwrap().to_string_lossy().into_owned();
        let text = std::fs::read_to_string(file).expect("an example is a text");
        let mut example = Self {
            name,
            files: Vec::new(),
            marks: Vec::new(),
            answers: Vec::new(),
        };
        let mut part = Part::Title;
        for line in text.lines() {
            if let Some(header) = line.strip_prefix("==> ") {
                part = example.begin(header);
            } else {
                example.take(&part, line);
            }
        }
        example
    }

    fn begin(&mut self, header: &str) -> Part {
        if header == "answers" {
            return Part::Answers;
        }
        let (path, end) = match header.strip_suffix(" crlf") {
            Some(path) => (path, "\r\n"),
            None => (header, "\n"),
        };
        self.files.push(ExampleFile {
            path: path.to_owned(),
            text: String::new(),
        });
        Part::File(end)
    }

    fn take(&mut self, part: &Part, line: &str) {
        match part {
            Part::Title => {}
            Part::Answers => self.answers.push(answer(line)),
            Part::File(end) => {
                let name = &self.name;
                let file = self.files.last_mut().expect("a file has begun");
                if let Some(mark) = line.strip_prefix("~ ") {
                    self.marks.push(read_mark(name, file, mark));
                } else {
                    file.text.push_str(line);
                    file.text.push_str(end);
                }
            }
        }
    }
}

enum Part {
    Title,
    File(&'static str),
    Answers,
}

fn read_mark(example: &str, file: &ExampleFile, mark: &str) -> Mark {
    let mut words = mark.splitn(3, ' ');
    let name = words.next().unwrap_or_default();
    let kind = words.next().unwrap_or_default();
    let rest = words.next().unwrap_or_default();
    let (name, turn) = match name.split_once('@') {
        Some((name, turn)) => (name, turn.parse().expect("a turn is a number")),
        None => (name, 1),
    };
    let expected = match kind {
        "calls" => Expected::Leads(Relation::Calls, Named::read(rest)),
        "may_call" => Expected::Leads(Relation::MayCall, Named::read(rest)),
        "references" => Expected::Leads(Relation::References, Named::read(rest)),
        "gap" => Expected::Gap(rest.to_owned()),
        "type" => Expected::Types(rest.split('|').map(|name| name.trim().to_owned()).collect()),
        "nowhere" => Expected::Nowhere,
        other => panic!("{example}: {other:?} is no kind of mark"),
    };
    let start = file
        .text
        .trim_end_matches(['\r', '\n'])
        .rfind('\n')
        .map_or(0, |end| end + 1);
    let within = places_of(&file.text[start..], name)
        .nth(turn - 1)
        .unwrap_or_else(|| panic!("{example}: {mark:?} names nothing on its line"));
    Mark {
        path: file.path.clone(),
        line: u32::try_from(file.text.lines().count()).expect("a short file"),
        offset: u32::try_from(start + within).expect("a short file"),
        written: mark.to_owned(),
        expected,
    }
}

/// Where the name stands in the line as a whole word.
fn places_of<'a>(line: &'a str, name: &'a str) -> impl Iterator<Item = usize> + 'a {
    let in_word = |letter: char| letter.is_alphanumeric() || letter == '_';
    line.match_indices(name)
        .filter(move |(at, _)| {
            let before = line[..*at].chars().next_back();
            let after = line[at + name.len()..].chars().next();
            !before.is_some_and(in_word) && !after.is_some_and(in_word)
        })
        .map(|(at, _)| at)
}

fn answer(line: &str) -> Asked {
    let (kind, rest) = line.split_once(' ').expect("an answer has a kind");
    match kind {
        "unknown" => Asked::Unknown(rest.to_owned()),
        "implementations" => {
            let (of, list) = rest.split_once(" = ").expect("a list of implementations");
            let list = split_list(list)
                .map(|item| match item.strip_prefix("test ") {
                    Some(item) => (true, Named::read(item)),
                    None => (false, Named::read(item)),
                })
                .collect();
            Asked::Implementations(Named::read(of), list)
        }
        "ambiguous" => {
            let (name, list) = rest.split_once(" = ").expect("a list of declarations");
            Asked::Ambiguous(name.to_owned(), split_list(list).map(Named::read).collect())
        }
        other => panic!("{other:?} is no kind of answer"),
    }
}

fn split_list(list: &str) -> impl Iterator<Item = &str> {
    list.split(", ")
        .map(str::trim)
        .filter(|item| !item.is_empty())
}
