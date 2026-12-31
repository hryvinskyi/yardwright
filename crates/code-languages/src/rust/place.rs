//! The module that a file is, and where the files of its modules stand.

#[cfg(test)]
#[path = "place_tests.rs"]
mod tests;

use yw_code_model::names::RelativePath;

/// What a path says of a file of Rust.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct FilePlace {
    /// The module the file is, from the root of the repository.
    pub(super) module: Vec<String>,
    /// Where the files of the modules stand that it declares: one place, or each of two when the path
    /// does not say whether the file is a program or a module.
    pub(super) children: Vec<Vec<String>>,
    /// Whether its name says that it is the first file of a program or a library, so that no module is
    /// above it.
    is_first: bool,
}

impl FilePlace {
    pub(super) fn of(path: &RelativePath) -> Self {
        let mut directory: Vec<String> = path.parts().map(str::to_owned).collect();
        let file = directory.pop().unwrap_or_default();
        let stem = file.strip_suffix(".rs").unwrap_or(&file);
        if matches!(stem, "lib" | "main" | "mod") {
            return Self {
                module: directory.clone(),
                children: vec![directory],
                is_first: stem != "mod",
            };
        }
        let mut module = directory.clone();
        module.push(stem.to_owned());
        let stands = Stands::of(&directory, stem);
        Self {
            children: match stands {
                Stands::Program => vec![directory],
                Stands::Module => vec![module.clone()],
                Stands::Either => vec![directory, module.clone()],
            },
            module,
            is_first: false,
        }
    }

    /// The module above the file's. A file that is a program by its place may be a module of another
    /// program beside it.
    pub(super) fn above(&self) -> Option<Vec<String>> {
        let (_, above) = self.module.split_last()?;
        (!self.is_first).then(|| above.to_vec())
    }
}

/// What a file is for Cargo by where it stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stands {
    /// A program of its own.
    Program,
    /// A module of a program or a library.
    Module,
    /// One of the two: below `src` a directory `tests` or a file `build.rs` is that of a module, or
    /// that of a package which stands there.
    Either,
}

impl Stands {
    fn of(directory: &[String], stem: &str) -> Self {
        let of_a_package = if directory.iter().any(|part| part == "src") {
            Self::Either
        } else {
            Self::Program
        };
        match directory {
            [.., source, last] if source == "src" && last == "bin" => Self::Program,
            [.., last] if matches!(last.as_str(), "tests" | "examples" | "benches") => of_a_package,
            _ if stem == "build" => of_a_package,
            _ => Self::Module,
        }
    }
}
