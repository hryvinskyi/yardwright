//! Paths from the top of a folder.

/// Whether `path` names something in a folder or below it, whatever lies there: words between `/`, none
/// of them empty, `.` or `..`.
pub(crate) fn lies_below(path: &str) -> bool {
    path.split('/').all(|part| !matches!(part, "" | "." | ".."))
}
