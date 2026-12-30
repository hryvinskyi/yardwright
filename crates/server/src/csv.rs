//! A table as text that a spreadsheet program opens: RFC 4180, in UTF-8 with the mark that tells such
//! a program so.

use std::borrow::Cow;

/// What stands at the start of the file: without it a spreadsheet program reads other letters than
/// those of the text.
pub const MARK: &str = "\u{feff}";

/// One cell of a row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cell<'a> {
    /// Text somebody wrote. What a spreadsheet program would run as a formula has a `'` before it, by
    /// which such a program takes it for text.
    Text(Cow<'a, str>),
    /// A number, a time or a word of the service itself, written as it is.
    Value(String),
    /// Nothing.
    Empty,
}

/// The characters a spreadsheet program takes for the start of a formula, the wide forms of an East
/// Asian keyboard among them.
const FORMULA_STARTS: [char; 8] = ['=', '+', '-', '@', '＝', '＋', '－', '＠'];

/// The cells as one row with the end of its line.
pub fn row<'a>(cells: impl IntoIterator<Item = Cell<'a>>) -> String {
    let written: Vec<Cow<'a, str>> = cells.into_iter().map(Cell::written).collect();
    written.join(",") + "\r\n"
}

impl<'a> Cell<'a> {
    fn written(self) -> Cow<'a, str> {
        match self {
            Self::Text(text) => quoted(as_text(text)),
            Self::Value(value) => Cow::Owned(value),
            Self::Empty => Cow::Borrowed(""),
        }
    }
}

/// What ends a cell or a row besides a comma in a program that is set to another separator, as many
/// are where the comma stands in numbers. Such a program does not see the quotes around a text. A
/// program may also skip a tab or a line's end that a cell begins with.
const OTHER_ENDS: [char; 4] = [';', '\t', '\r', '\n'];

/// The text with a `'` before each part of it that a spreadsheet program would run, at its start or
/// where such a program may start another cell.
fn as_text(text: Cow<'_, str>) -> Cow<'_, str> {
    let runs = |part: &str| {
        part.trim_start_matches([' ', '"'])
            .starts_with(FORMULA_STARTS)
    };
    let parts = || text.split_inclusive(OTHER_ENDS);
    if !parts().any(runs) {
        return text;
    }
    let guarded = parts().map(|part| format!("{}{part}", if runs(part) { "'" } else { "" }));
    Cow::Owned(guarded.collect())
}

/// The text in quotes when it holds a character that ends a cell or a row, or a quote.
fn quoted(text: Cow<'_, str>) -> Cow<'_, str> {
    if text.contains([',', '"']) || text.contains(OTHER_ENDS) {
        Cow::Owned(format!("\"{}\"", text.replace('"', "\"\"")))
    } else {
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cell_is_quoted_where_the_format_asks_for_it_and_never_read_as_a_formula() {
        for (text, written) in [
            ("Refund rounding", "Refund rounding"),
            ("", ""),
            ("Totals, rounded", "\"Totals, rounded\""),
            ("The \"net\" total", "\"The \"\"net\"\" total\""),
            ("Totals\nround down", "\"Totals\nround down\""),
            ("Totals\rround down", "\"Totals\rround down\""),
            ("a = b + c - d @ e", "a = b + c - d @ e"),
            ("=1+1", "'=1+1"),
            ("+1", "'+1"),
            ("-1", "'-1"),
            ("@SUM(A1)", "'@SUM(A1)"),
            ("＝1", "'＝1"),
            ("＋1", "'＋1"),
            ("－1", "'－1"),
            ("＠SUM(A1)", "'＠SUM(A1)"),
            ("\t=1+1", "\"\t'=1+1\""),
            ("\r=1+1", "\"\r'=1+1\""),
            ("Steps:\n\tmake", "\"Steps:\n\tmake\""),
            ("  =1+1", "'  =1+1"),
            ("\n=1+1", "\"\n'=1+1\""),
            ("=\"a\",1", "\"'=\"\"a\"\",1\""),
            ("Totals; rounded", "\"Totals; rounded\""),
            ("Totals\trounded", "\"Totals\trounded\""),
            ("x;=1+1", "\"x;'=1+1\""),
            ("x\t=1+1", "\"x\t'=1+1\""),
            ("x\n=1+1", "\"x\n'=1+1\""),
            ("x\r\n+1", "\"x\r\n'+1\""),
            ("x; \"=1+1\"", "\"x;' \"\"=1+1\"\"\""),
            ("x, =1+1", "\"x, =1+1\""),
        ] {
            let written = format!("{written}\r\n");
            assert_eq!(row([Cell::Text(text.into())]), written, "{text:?}");
        }
    }

    #[test]
    fn a_row_keeps_its_empty_cells_and_leaves_a_value_as_it_is() {
        let cells = [
            Cell::Value("-1".to_owned()),
            Cell::Empty,
            Cell::Text("a".into()),
            Cell::Empty,
        ];
        assert_eq!(row(cells), "-1,,a,\r\n");
    }
}
