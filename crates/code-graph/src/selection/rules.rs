//! The rules by which the path of a file decides whether it is read.

use serde::Serialize;
use yw_code_languages::is_program;
use yw_code_model::names::RelativePath;
use yw_code_model::snapshot::SelectionVersion;

/// The version of these rules and of the limits of size. The number is raised with every change by which
/// another file would be read: a graph that was made by other rules is made anew.
pub(crate) const RULES: SelectionVersion = SelectionVersion(4);

/// The directories that hold what a tool put there: dependencies, and what was built.
const NOT_WRITTEN_HERE: [&str; 9] = [
    "vendor",
    "node_modules",
    "target",
    "dist",
    "build",
    "out",
    "coverage",
    "__pycache__",
    "var",
];

/// The endings of files that hold no code: documents, data, pictures, fonts, sounds and archives. A
/// language or a configuration that names classes is not among them, whether or not anything reads it.
const WITHOUT_CODE: [&str; 52] = [
    "md", "markdown", "txt", "text", "rst", "adoc", "pdf", "doc", "docx", "odt", "rtf", "log",
    "json", "jsonl", "csv", "tsv", "lock", "map", "po", "mo", "pot", "xlf", "xliff", "png", "jpg",
    "jpeg", "gif", "webp", "avif", "bmp", "ico", "icns", "svg", "tif", "tiff", "psd", "woff",
    "woff2", "ttf", "otf", "eot", "mp3", "mp4", "wav", "ogg", "webm", "mov", "zip", "gz", "tar",
    "bz2", "xz",
];

/// The endings of files in which keys and passwords are kept, whole stores of them among these.
const OF_SECRETS: [&str; 12] = [
    "pem", "key", "p8", "p12", "pfx", "jks", "keystore", "kdbx", "ppk", "env", "tfvars", "tfstate",
];

/// The beginnings of such names that code has too, as `id_map.rs`. They count for settings, for data and
/// for a name without an ending.
const OF_SECRETS_OR_CODE: [&str; 4] = ["id_", "credentials", "secret", "auth.json"];

/// The endings that say only that a file is a copy of another one, or is filled in to become one. What
/// it holds is said by the name in front of them.
const OF_COPIES: [&str; 15] = [
    "bak", "backup", "old", "orig", "save", "copy", "dist", "example", "sample", "template",
    "tmpl", "tpl", "j2", "jinja", "erb",
];

/// The endings of pages, templates of pages, styles and schemas. Such a file is named after what it shows
/// or describes, as a program is after what it does.
const OF_PAGES: [&str; 27] = [
    "asp", "aspx", "cshtml", "css", "ejs", "gql", "graphql", "graphqls", "haml", "hbs", "heex",
    "htm", "html", "jsp", "less", "liquid", "mustache", "prisma", "proto", "pug", "razor", "sass",
    "scss", "slim", "styl", "thrift", "twig",
];

/// The endings of files with settings. One that is filled in by the means of a page has its own ending
/// somewhere in front of that of the page.
const OF_SETTINGS: [&str; 12] = [
    "cfg",
    "cnf",
    "conf",
    "config",
    "hcl",
    "ini",
    "json",
    "properties",
    "toml",
    "xml",
    "yaml",
    "yml",
];

/// The names of documents that have no ending, or one that says whose they are.
const DOCUMENTS: [&str; 8] = [
    "license",
    "licence",
    "copying",
    "notice",
    "readme",
    "changelog",
    "authors",
    "codeowners",
];

/// Why a file that Git knows is left out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Exclusion {
    /// It stands below a directory for dependencies or for what is built, or its path has a part
    /// that begins with a dot.
    Directory,
    /// Its name is one that keys and passwords are kept under.
    Secret,
    /// It is a link or another repository, or it is reached through a link.
    NotAFile,
    /// Its path cannot be written as the place of an answer.
    Name,
}

impl Exclusion {
    /// The reason as a person reads it.
    pub const fn words(self) -> &'static str {
        match self {
            Self::Directory => "in a directory of dependencies, of built files or hidden",
            Self::Secret => "may hold a secret",
            Self::NotAFile => "a link or another repository",
            Self::Name => "a path that no answer can name",
        }
    }
}

/// The rule by which the path of a file leaves it out, whatever the file is.
pub(crate) fn exclusion(path: &RelativePath, is_source: bool) -> Option<Exclusion> {
    if path.as_str().contains(['\\', ':']) {
        return Some(Exclusion::Name);
    }
    if is_secret(path.file_name(), is_source) {
        return Some(Exclusion::Secret);
    }
    let mut above = path.parts();
    let name = above.next_back();
    let is_hidden = name.is_some_and(|name| name.starts_with('.'));
    (is_hidden || above.any(is_apart)).then_some(Exclusion::Directory)
}

/// Whether every file below a directory is left out.
pub(crate) fn is_apart_directory(path: &RelativePath) -> bool {
    path.as_str().contains(['\\', ':']) || path.parts().any(is_apart)
}

/// Whether this part of a path is a directory for dependencies or for what is built, or a hidden one.
fn is_apart(part: &str) -> bool {
    part.starts_with('.') || NOT_WRITTEN_HERE.contains(&part)
}

/// Whether keys or passwords are kept under this name. A copy or a template of a file holds what the file
/// holds, so that it is judged by the name of the file.
fn is_secret(name: &str, is_source: bool) -> bool {
    let name = name.to_ascii_lowercase();
    let name = without_copies(&name);
    let is_of_secrets = |ending: &str| OF_SECRETS.contains(&ending);
    let endings = name.split_once('.').map_or("", |(_, endings)| endings);
    let mut endings = endings.rsplit('.');
    let ending = endings.next().unwrap_or_default();
    if is_of_secrets(ending) || name.starts_with(".env") {
        return true;
    }
    if is_source || is_program(name) {
        return false;
    }
    let is_filled_in = endings.clone().any(|one| OF_SETTINGS.contains(&one));
    let is_page = OF_PAGES.contains(&ending) && !is_filled_in;
    let mut beginnings = OF_SECRETS_OR_CODE.iter();
    endings.any(is_of_secrets) || (!is_page && beginnings.any(|one| name.starts_with(one)))
}

/// A name without the endings that only say how its file came to be.
fn without_copies(name: &str) -> &str {
    let mut own = name;
    while let Some((stem, ending)) = own.rsplit_once('.')
        && !stem.is_empty()
        && OF_COPIES.contains(&ending)
    {
        own = stem;
    }
    own
}

/// Whether a file that nothing reads is known to hold no code, so that not even its names are told.
pub(crate) fn is_without_code(path: &RelativePath) -> bool {
    let name = path.file_name().to_ascii_lowercase();
    let Some((stem, ending)) = name.rsplit_once('.') else {
        let whose = name
            .split_once('-')
            .map_or(name.as_str(), |(document, _)| document);
        return DOCUMENTS.contains(&whose);
    };
    !stem.is_empty() && WITHOUT_CODE.contains(&ending)
}
