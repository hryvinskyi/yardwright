//! The module that a file is, and where the files of its modules stand.

use yw_code_model::names::RelativePath;

/// What a path says of a file of Rust.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct FilePlace {
    /// The module the file is, from the root of the repository.
    pub(super) module: Vec<String>,
    /// Where the files of the modules stand that it declares.
    pub(super) children: Vec<String>,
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
                children: directory,
                is_root: stem != "mod",
            };
        }
        let is_root = is_program(&directory, stem);
        let mut module = directory.clone();
        module.push(stem.to_owned());
        Self {
            children: if is_root { directory } else { module.clone() },
            module,
            is_root,
        }
    }

    /// The module above the file's.
    pub(super) fn above(&self) -> Option<Vec<String>> {
        let (_, above) = self.module.split_last()?;
        (!self.is_root).then(|| above.to_vec())
    }
}

/// Whether Cargo makes a program of its own of a file by where it stands.
fn is_program(directory: &[String], stem: &str) -> bool {
    let in_source = directory.iter().any(|part| part == "src");
    match directory {
        [.., source, last] if source == "src" && last == "bin" => true,
        [.., last] if matches!(last.as_str(), "tests" | "examples" | "benches") => !in_source,
        _ => stem == "build" && !in_source,
    }
}
