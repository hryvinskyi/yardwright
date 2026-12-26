//! Plain text in a document that a forge shows as Markdown.

/// The brackets and quotes that can stand around an address, each with the one that closes it.
const AROUND: [(char, char); 6] = [
    ('(', ')'),
    ('[', ']'),
    ('{', '}'),
    ('“', '”'),
    ('‘', '’'),
    ('«', '»'),
];

/// What ends a link that a forge makes of an address, and shows nothing.
const END_OF_A_LINK: &str = "<!-- -->";

/// What stands after an `@` so that no name follows it: a blank of no width. A comment is not enough:
/// in a table, or beside mathematics, a forge drops it before it looks for names.
pub(super) const NO_NAME: &str = "&#x200B;";

/// What a forge leaves out of a link by itself where it stands at the end of an address.
const LEFT_OUT: [char; 11] = ['?', '!', '.', ',', ':', ';', '*', '_', '~', '\'', '"'];

/// `line`, which is one line of plain text, as Markdown for a paragraph or an entry of a list.
///
/// - No tag, comment or named character opens in it, and a backslash is shown.
/// - `*`, `[`, `]` and `~` are shown, and so is `_` that does not stand inside a word. So it holds no
///   emphasis, no struck text, no picture, and no link but an address that is written out.
/// - It begins no quote, heading, list or rule.
/// - No name in it is called.
///
/// Code between paired backticks is kept as code: a forge reads neither a name nor a tag there. An
/// address keeps its characters, apart from an `@`, and a link that a forge makes of it takes in
/// nothing that stands around it. What else a forge makes of plain words, such as the number of an
/// issue, is left to it.
pub(super) fn of_plain(line: &str) -> String {
    let mark = mark_of_a_block(line);
    let mut markdown = String::new();
    let mut before = None;
    let mut at = 0;
    while let Some(rest) = line.get(at..)
        && let Some(character) = rest.chars().next()
    {
        let run = rest.len() - rest.trim_start_matches('`').len();
        let address = address_at(line, at).map(|address| without_named_characters(address, rest));
        let taken = if let Some(address) = address {
            markdown.push_str(&calling_nobody(address));
            let word = rest.split(char::is_whitespace).next().unwrap_or(rest);
            let after = word.strip_prefix(address).unwrap_or_default();
            if after.chars().all(|c| c == ')' || LEFT_OUT.contains(&c)) {
                // Written with a backslash, a mark would be left out and the backslash taken in.
                markdown.push_str(after);
                word
            } else {
                markdown.push_str(END_OF_A_LINK);
                address
            }
        } else if let Some(code) = code_of(rest, run) {
            if ends_in_an_address(line.get(..at).unwrap_or_default())
                && !markdown.ends_with(END_OF_A_LINK)
            {
                markdown.push_str(END_OF_A_LINK);
            }
            markdown.push_str(code);
            code
        } else if run > 0 {
            markdown.push_str(&r"\`".repeat(run));
            rest.get(..run).unwrap_or(rest)
        } else {
            let after = rest.get(character.len_utf8()..).unwrap_or_default();
            if mark == Some(at) {
                markdown.push('\\');
            }
            push_shown(&mut markdown, before, character, after);
            rest.get(..character.len_utf8()).unwrap_or(rest)
        };
        // A forge looks for a name right after a link as at the beginning of a text.
        before = taken.chars().next_back().filter(|_| address.is_none());
        at += taken.len();
    }
    markdown
}

/// The address that begins at `at` in `text`, as far as a forge should make a link of it: without
/// what stands around it, and only up to an `@` that a user's name before the host ends with.
///
/// A forge can still make no link of it, inside brackets or a tag for example, or see its end
/// elsewhere. Such a wrong guess spoils a look and calls nobody, as long as the address is written by
/// [`calling_nobody`] and every `@` outside it is made harmless too.
pub(super) fn address_at(text: &str, at: usize) -> Option<&str> {
    let (before, rest) = text.split_at_checked(at)?;
    let host = after_the_beginning(before.chars().next_back(), rest)?;
    if !host.starts_with(|c: char| c.is_ascii_alphanumeric() || !c.is_ascii()) {
        return None;
    }
    let host_at = rest.len() - host.len();
    let user = host
        .find(['/', '?', '#', '@'])
        .filter(|&end| host.get(end..).is_some_and(|rest| rest.starts_with('@')));
    let end = user.map_or(rest.len(), |user| host_at + user);
    let address = without_surroundings(rest.get(..end)?, before);
    Some(address.trim_end_matches(LEFT_OUT))
}

/// `address`, which holds no `@` before its path, calling nobody and leading to the same page.
pub(super) fn calling_nobody(address: &str) -> String {
    address.replace('@', "%40")
}

/// Whether a forge reads a name after an `@` that stands after `before`.
pub(super) fn is_a_name_read_after(before: Option<char>) -> bool {
    !before.is_some_and(|c| c.is_ascii_alphanumeric())
}

/// Whether `text` can end in an address, of any kind, that goes on past its end. No blank outside
/// ASCII ends one.
pub(super) fn ends_in_an_address(text: &str) -> bool {
    let word = text
        .rsplit(|c: char| c.is_ascii_whitespace())
        .next()
        .unwrap_or_default();
    word.contains("://") || word.contains("www.")
}

/// What follows `https://` or `www.` in `rest`, where a forge begins a link with it after the
/// character `before`.
fn after_the_beginning(before: Option<char>, rest: &str) -> Option<&str> {
    let scheme = ["https://", "http://"].into_iter().find_map(|scheme| {
        rest.split_at_checked(scheme.len())
            .filter(|(begins, _)| begins.eq_ignore_ascii_case(scheme))
    });
    if let Some((_, host)) = scheme {
        return (!before.is_some_and(|c| c.is_ascii_alphabetic())).then_some(host);
    }
    rest.strip_prefix("www.")
        .filter(|_| before.is_none_or(|c| c.is_whitespace() || matches!(c, '*' | '_' | '~' | '(')))
}

/// The beginning of `text` up to the first blank, angle bracket, quote or backtick, or up to what
/// closes a bracket that `before` leaves open or the mark that it ends with.
fn without_surroundings<'a>(text: &'a str, before: &str) -> &'a str {
    let mut around = Vec::new();
    before.chars().for_each(|c| follow(&mut around, c));
    let mark = before.chars().next_back();
    let mut open = Vec::new();
    let end = text.char_indices().find(|&(at, c)| {
        let is_paired = open.last() == Some(&c);
        follow(&mut open, c);
        c.is_whitespace()
            || matches!(c, '<' | '>' | '"' | '`')
            || !is_paired && around.contains(&c)
            || mark == Some(c) && closes_a_mark(c, text.get(at..).unwrap_or_default())
    });
    end.and_then(|(at, _)| text.get(..at)).unwrap_or(text)
}

/// Keeps `open`, which holds what closes each bracket that stands open, true after `c`.
fn follow(open: &mut Vec<char>, c: char) {
    if let Some((_, closing)) = AROUND.iter().find(|(opening, _)| *opening == c) {
        open.push(*closing);
    } else if open.last() == Some(&c) {
        open.pop();
    }
}

/// Whether `mark`, which `rest` begins with and which stands before the address too, ends it there. A
/// `*` does. The others are common inside an address, and end it only where no more of one follows.
fn closes_a_mark(mark: char, rest: &str) -> bool {
    let goes_on = rest
        .trim_start_matches(mark)
        .starts_with(|c: char| c.is_alphanumeric() || "/(?#=&%.-".contains(c));
    mark == '*' || matches!(mark, '_' | '~' | '\'') && !goes_on
}

/// `address`, which `rest` begins with, up to the first ampersand that would make it hold a named
/// character: where a forge makes no link of it, that character is shown, and it can be an `@`.
fn without_named_characters<'a>(address: &'a str, rest: &str) -> &'a str {
    address
        .match_indices('&')
        .find(|(at, _)| rest.get(at + 1..).is_some_and(names_a_character))
        .and_then(|(at, _)| address.get(..at))
        .unwrap_or(address)
}

/// The code that the `run` backticks at the beginning of `text` open, up to and with the next
/// backticks that are exactly as many.
fn code_of(text: &str, run: usize) -> Option<&str> {
    if run == 0 {
        return None;
    }
    let mut at = run;
    while let Some(next) = text.get(at..)?.find('`') {
        let from = text.get(at + next..)?;
        let long = from.len() - from.trim_start_matches('`').len();
        at += next + long;
        if long == run {
            return text.get(..at);
        }
    }
    None
}

/// Where in `line` the character stands that makes it begin a quote, a heading, an entry of a list or
/// a rule across the page.
fn mark_of_a_block(line: &str) -> Option<usize> {
    let ends_a_mark = |after: &str| after.is_empty() || after.starts_with(' ');
    let digits = line.len() - line.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let after_number = line
        .get(digits..)
        .and_then(|rest| rest.strip_prefix(['.', ')']));
    if (1..=9).contains(&digits) && after_number.is_some_and(ends_a_mark) {
        return Some(digits);
    }
    let begins = line.starts_with('>')
        || line.starts_with('#') && ends_a_mark(line.trim_start_matches('#'))
        || line.strip_prefix(['-', '+']).is_some_and(ends_a_mark)
        || line.starts_with('-') && line.chars().all(|c| matches!(c, '-' | ' '));
    begins.then_some(0)
}

/// Adds `character`, which stands between `before` and `after` outside code, to `markdown` so that a
/// forge shows it.
fn push_shown(markdown: &mut String, before: Option<char>, character: char, after: &str) {
    let is_inside_a_word =
        || before.is_some_and(char::is_alphanumeric) && after.starts_with(char::is_alphanumeric);
    match character {
        '<' => markdown.push_str("&lt;"),
        '@' if is_a_name_read_after(before) => markdown.extend(["@", NO_NAME]),
        '&' if names_a_character(after) => markdown.push_str("&amp;"),
        '\\' | '*' | '[' | ']' | '~' => markdown.extend(['\\', character]),
        '_' if !is_inside_a_word() => markdown.push_str(r"\_"),
        shown => markdown.push(shown),
    }
}

/// Whether an ampersand before `text` makes it stand for another character, as `#64;` does for `@`.
fn names_a_character(text: &str) -> bool {
    text.split_once(';').is_some_and(|(name, _)| {
        !name.is_empty() && name.chars().all(|c| c == '#' || c.is_ascii_alphanumeric())
    })
}

#[cfg(test)]
#[path = "markdown_tests.rs"]
mod tests;
