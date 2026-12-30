//! How a line of a text stands among the others.

/// How far a line is indented.
pub(super) fn depth(line: &str) -> usize {
    let blank = line.chars().take_while(|letter| letter.is_whitespace());
    blank.count()
}

/// How far the first name of a line is indented, and the line from there on. The signs of the entries of
/// a list count as blank.
pub(super) fn first_name(line: &str) -> (usize, &str) {
    let mut rest = line;
    let mut depth_so_far = 0;
    loop {
        depth_so_far += depth(rest);
        rest = rest.trim_start();
        match rest.strip_prefix("- ") {
            Some(entry) => {
                depth_so_far += 2;
                rest = entry;
            }
            None => return (depth_so_far, rest),
        }
    }
}

/// Whether a line is empty or a comment, so that it ends nothing.
pub(super) fn is_beside(line: &str) -> bool {
    let line = line.trim_start();
    line.is_empty() || line.starts_with(['#', ';']) || line.starts_with("//")
}
