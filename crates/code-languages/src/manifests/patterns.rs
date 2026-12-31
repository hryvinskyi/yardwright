//! Patterns for the names of files and directories.

/// Whether a name is what a pattern describes.
pub(super) fn matches_part(pattern: &str, name: &str) -> bool {
    let Some((first, others)) = pattern.split_once('*') else {
        return pattern == name;
    };
    let Some(mut rest) = name.strip_prefix(first) else {
        return false;
    };
    let mut pieces: Vec<&str> = others.split('*').collect();
    let last = pieces.pop().unwrap_or_default();
    for piece in pieces {
        let Some((_, behind)) = rest.split_once(piece) else {
            return false;
        };
        rest = behind;
    }
    rest.ends_with(last)
}

/// Whether a path is what a pattern describes, in which `**` stands for any number of parts.
pub(super) fn matches_path(pattern: &[String], path: &[String]) -> bool {
    let (mut at, mut inside) = (0, 0);
    // Where to go on from when what follows a `**` turns out not to fit.
    let mut again: Option<(usize, usize)> = None;
    while let Some(part) = path.get(inside) {
        match pattern.get(at) {
            Some(own) if own == "**" => {
                at += 1;
                again = Some((at, inside));
            }
            Some(own) if matches_part(own, part) => {
                at += 1;
                inside += 1;
            }
            Some(_) | None => {
                let Some((behind, taken)) = again else {
                    return false;
                };
                again = Some((behind, taken + 1));
                (at, inside) = (behind, taken + 1);
            }
        }
    }
    let rest = pattern.get(at..).unwrap_or_default();
    rest.iter().all(|part| part == "**")
}
