//! Which of two kinds a plain file is of. In settings a value may follow its name without a sign; in a
//! program a name mostly stands without being given anything.

/// What a plain file is, by the ending of its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    /// The code of a program, a page or a sheet of styles.
    Program,
    /// Everything else: settings, data, scripts of a shell and files without an ending.
    Settings,
}

/// The endings of files that hold code. The languages that an adapter reads are among them, because their
/// files are read as plain text when the adapter gives out.
const OF_PROGRAMS: [&str; 132] = [
    "adb", "ads", "as", "asm", "asp", "aspx", "astro", "c", "cbl", "cc", "cjs", "cl", "clj",
    "cljc", "cljs", "cob", "coffee", "cpp", "cppm", "cr", "cs", "cshtml", "css", "cts", "cu",
    "cuh", "cxx", "d", "dart", "ejs", "el", "elm", "erb", "erl", "ex", "exs", "f", "f90", "f95",
    "for", "fs", "fsi", "fsx", "gemspec", "gleam", "glsl", "go", "gql", "graphql", "graphqls",
    "groovy", "h", "haml", "hbs", "heex", "hh", "hlsl", "hpp", "hrl", "hs", "htm", "html", "hx",
    "hxx", "inl", "ino", "ipp", "ixx", "java", "jl", "js", "jsp", "jsx", "kt", "kts", "less",
    "lhs", "liquid", "lisp", "lua", "m", "metal", "mjs", "ml", "mli", "mm", "mts", "mustache",
    "nim", "odin", "pas", "php", "phtml", "pl", "pm", "prisma", "proto", "pug", "py", "pyi", "r",
    "rake", "raku", "razor", "rb", "rkt", "rs", "s", "sass", "scala", "scm", "scss", "slim", "sol",
    "styl", "sv", "svelte", "swift", "thrift", "tpp", "ts", "tsx", "twig", "v", "vb", "vbs", "vhd",
    "vhdl", "vue", "wat", "wgsl", "zig",
];

/// Whether a file with this name holds code, whether or not anything reads its language.
pub fn is_program(name: &str) -> bool {
    let ending = name.rsplit_once('.').map(|(_, ending)| ending);
    ending.is_some_and(|ending| OF_PROGRAMS.contains(&ending.to_ascii_lowercase().as_str()))
}

impl Kind {
    pub(super) fn of(name: &str) -> Self {
        if is_program(name) {
            Self::Program
        } else {
            Self::Settings
        }
    }
}
