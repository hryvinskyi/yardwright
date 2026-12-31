//! Which plain files hold a program.

/// The endings of files that hold code. The languages that an adapter reads are among them, because their
/// files are read as plain text when the adapter gives out. Templates, pages, styles, markup and schemas
/// are not: such a file says what it holds by the rest of its name, as `credentials.html` does.
const OF_PROGRAMS: [&str; 104] = [
    "adb", "ads", "as", "asm", "astro", "c", "cbl", "cc", "cjs", "cl", "clj", "cljc", "cljs",
    "cob", "coffee", "cpp", "cppm", "cr", "cs", "cts", "cu", "cuh", "cxx", "d", "dart", "el",
    "elm", "erl", "ex", "exs", "f", "f90", "f95", "for", "fs", "fsi", "fsx", "gemspec", "gleam",
    "glsl", "go", "groovy", "h", "hh", "hlsl", "hpp", "hrl", "hs", "hx", "hxx", "inl", "ino",
    "ipp", "ixx", "java", "jl", "js", "jsx", "kt", "kts", "lhs", "lisp", "lua", "m", "metal",
    "mjs", "ml", "mli", "mm", "mts", "nim", "odin", "pas", "php", "phtml", "pl", "pm", "py", "pyi",
    "r", "rake", "raku", "rb", "rkt", "rs", "s", "scala", "scm", "sol", "sv", "svelte", "swift",
    "tpp", "ts", "tsx", "v", "vb", "vbs", "vhd", "vhdl", "vue", "wat", "wgsl", "zig",
];

/// Whether a file with this name holds code, whether or not anything reads its language.
pub fn is_program(name: &str) -> bool {
    let ending = name.rsplit_once('.').map(|(_, ending)| ending);
    ending.is_some_and(|ending| OF_PROGRAMS.contains(&ending.to_ascii_lowercase().as_str()))
}
