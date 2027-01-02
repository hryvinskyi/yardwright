//! Text made safe to show a person who decides by what they read.
//!
//! Whoever asks for a run chooses its arguments, its paths, its reason and the scripts it names. A line
//! break can make one argument look like two, a change of the direction can turn the end of a command
//! round, and enough spaces push a piece of it out of sight. So what could mislead the eye is written
//! as what it is, between two brackets: `⟨line feed⟩`, `⟨U+202E⟩`, `⟨300 spaces⟩`. The two brackets are
//! written so themselves, and no text can pretend that something was escaped in it. All other
//! characters, a backslash among them, stay as they are.
//!
//! Letters that are written from right to left stay too, and turn each other and the numbers between them
//! round where they are drawn. A window that draws such a text holds it in order with U+202D and U+202C;
//! neither is ever left in it here, so nothing in the text can end that.

use std::ops::RangeInclusive;

/// The brackets around what is not shown as it is.
const OPEN: char = '⟨';
const CLOSE: char = '⟩';

/// The characters beside the control characters and the spaces that show nothing themselves or change
/// the direction of what is around them: those Unicode tells a program to ignore when it cannot show
/// them, the marks around annotations and inside hieroglyphs, what stands for an object, and two symbols
/// that are blank. And those of private use, of which only a font says what they show: the system's own
/// show nothing for some of them.
const UNSEEN: [RangeInclusive<char>; 24] = [
    '\u{ad}'..='\u{ad}',
    '\u{34f}'..='\u{34f}',
    '\u{61c}'..='\u{61c}',
    '\u{115f}'..='\u{1160}',
    '\u{17b4}'..='\u{17b5}',
    '\u{180b}'..='\u{180f}',
    '\u{200b}'..='\u{200f}',
    '\u{202a}'..='\u{202e}',
    '\u{2060}'..='\u{206f}',
    '\u{2800}'..='\u{2800}',
    '\u{3164}'..='\u{3164}',
    '\u{e000}'..='\u{f8ff}',
    '\u{fe00}'..='\u{fe0f}',
    '\u{feff}'..='\u{feff}',
    '\u{ffa0}'..='\u{ffa0}',
    '\u{fff0}'..='\u{fffc}',
    '\u{13430}'..='\u{1343f}',
    '\u{1bca0}'..='\u{1bca3}',
    '\u{1d159}'..='\u{1d159}',
    '\u{1d173}'..='\u{1d17a}',
    '\u{e0000}'..='\u{e0fff}',
    '\u{f0000}'..='\u{ffffd}',
    '\u{100000}'..='\u{10fffd}',
    OPEN..=CLOSE,
];

/// What a tab is shown as in a text of several lines.
const TAB: &str = "    ";

/// The longest run of spaces inside a line of such a text that is shown as it is.
const MOST_SPACES: usize = 8;

/// The deepest indentation that is shown as it is. Deeper than any code is indented, it would push the
/// line out of sight as a run of spaces inside it does.
const MOST_INDENTATION: usize = 80;

/// `text` on one line, so that a person reads what is in it and nothing else. Control characters, line
/// breaks, spaces other than the plain one, and characters that are invisible or change the direction
/// are named; two or more plain spaces are counted, since enough of them wrap to what looks like a new
/// line. Nothing is cut.
pub fn shown(text: &str) -> String {
    let mut safe = String::with_capacity(text.len());
    write(&mut safe, text, 1);
    safe
}

/// `text` of several lines, such as a script: each on a line of its own after its number, and made safe
/// as by [`shown`], apart from the spaces that code is laid out with. A tab becomes four of them, an
/// indentation stays, and so do up to eight inside a line. Only a line feed ends a line; a carriage
/// return is named where it stands. Nothing is cut.
pub fn shown_lines(text: &str) -> String {
    let width = text.split_terminator('\n').count().to_string().len();
    let mut safe = String::with_capacity(text.len());
    for (number, line) in (1..).zip(text.split_terminator('\n')) {
        if number > 1 {
            safe.push('\n');
        }
        safe.push_str(&format!("{number:>width$}  {}", shown_line(line)));
    }
    safe
}

/// One such line, without a number.
pub fn shown_line(line: &str) -> String {
    let line = line.replace('\t', TAB);
    let mut safe = String::with_capacity(line.len());
    let indented_by = line.len() - line.trim_start_matches(' ').len();
    let (indentation, code) = line.split_at(indented_by);
    write(&mut safe, indentation, MOST_INDENTATION);
    write(&mut safe, code, MOST_SPACES);
    safe
}

/// Writes `text` to `safe`, with a run of more than `most_spaces` plain spaces as their number.
fn write(safe: &mut String, text: &str, most_spaces: usize) {
    let mut rest = text;
    while let Some(next) = rest.chars().next() {
        let spaces = rest.len() - rest.trim_start_matches(' ').len();
        let (written, after) = rest.split_at(spaces.max(next.len_utf8()));
        if spaces > most_spaces {
            name(safe, &format!("{spaces} spaces"));
        } else if spaces == 0 && misleads(next) {
            match next {
                '\n' => name(safe, "line feed"),
                '\r' => name(safe, "carriage return"),
                '\t' => name(safe, "tab"),
                _ => name(safe, &format!("U+{:04X}", u32::from(next))),
            }
        } else {
            safe.push_str(written);
        }
        rest = after;
    }
}

/// Whether a character is not to be shown as it is.
fn misleads(character: char) -> bool {
    character.is_control()
        || (character.is_whitespace() && character != ' ')
        || UNSEEN.iter().any(|range| range.contains(&character))
}

fn name(safe: &mut String, what: &str) {
    safe.push(OPEN);
    safe.push_str(what);
    safe.push(CLOSE);
}

#[cfg(test)]
mod tests;
