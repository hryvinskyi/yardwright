//! The module that a file is, and where the files of its modules stand.

use yw_code_model::names::RelativePath;

/// What a path says of a file of Rust.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct FilePlace {
    /// The module the file is, from the root of the repository.
    pub(super) module: Vec<String>,
    /// Where the files of the modules stand that it declares: one place, or each of two when the path
    /// does not say whether the file is a program or a module.
    pub(super) children: Vec<Vec<String>>,
    /// Whether it is the first file of a program or a library, so that no module is above it.
    pub(super) is_root: bool,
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
                is_root: stem != "mod",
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
            is_root: stands == Stands::Program,
        }
    }

    /// The module above the file's.
    pub(super) fn above(&self) -> Option<Vec<String>> {
        let (_, above) = self.module.split_last()?;
        (!self.is_root).then(|| above.to_vec())
    }
}

/// What a file is for Cargo by where it stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stands {
    /// A program of its own.
    Program,
    /// A module of a program or a library.
    Module,
    /// One of the two: below `src` a directory `tests` is that of a module, or that of a package
    /// which stands there.
    Either,
}

impl Stands {
    fn of(directory: &[String], stem: &str) -> Self {
        let in_source = directory.iter().any(|part| part == "src");
        match directory {
            [.., source, last] if source == "src" && last == "bin" => Self::Program,
            [above @ .., last] if matches!(last.as_str(), "tests" | "examples" | "benches") => {
                if !in_source {
                    Self::Program
                } else if above.last().is_some_and(|part| part == "src") {
                    Self::Module
                } else {
                    Self::Either
                }
            }
            _ if stem == "build" && !in_source => Self::Program,
            _ => Self::Module,
        }
    }
}
