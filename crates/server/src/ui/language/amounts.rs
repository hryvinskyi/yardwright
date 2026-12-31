//! Amounts in the language of the answer: which text goes with one, and how a size is read.

use std::fmt;

use yw_domain::item::{FileSize, ReadSize, SizeUnit};

use crate::ui::language::Language;

/// Something that says how many there are.
pub trait Amount: fmt::Display {
    fn amount(&self) -> u64;

    /// The text for this many in Ukrainian, which tells one, a few and many apart.
    fn in_ukrainian(&self, texts: [&'static str; 3]) -> &'static str {
        texts[ukrainian_form(self.amount())]
    }

    /// The text for this many, in the language of the answer: English tells one from more.
    fn form(&self, english: [&'static str; 2], ukrainian: [&'static str; 3]) -> &'static str {
        match Language::now() {
            Language::English => english[usize::from(self.amount() != 1)],
            Language::Ukrainian => self.in_ukrainian(ukrainian),
        }
    }
}

/// 1, 21, 101 are told as one; 2 to 4, 22, 34 as a few; 0, 5 to 20, 111 as many.
fn ukrainian_form(count: u64) -> usize {
    match (count % 10, count % 100) {
        (_, 11..=14) => 2,
        (1, _) => 0,
        (2..=4, _) => 1,
        _ => 2,
    }
}

impl Amount for u64 {
    fn amount(&self) -> u64 {
        *self
    }
}

impl Amount for u32 {
    fn amount(&self) -> u64 {
        u64::from(*self)
    }
}

impl Amount for usize {
    fn amount(&self) -> u64 {
        u64::try_from(*self).unwrap_or(u64::MAX)
    }
}

impl Amount for i64 {
    fn amount(&self) -> u64 {
        self.unsigned_abs()
    }
}

impl<T: Amount> Amount for &T {
    fn amount(&self) -> u64 {
        (*self).amount()
    }
}

/// The size of a file as a person reads it.
pub fn size_words(size: FileSize) -> String {
    match Language::now() {
        Language::English => size.to_string(),
        Language::Ukrainian => {
            let ReadSize {
                whole,
                tenths,
                unit,
            } = size.read();
            let name = match unit {
                SizeUnit::Bytes => ["байт", "байти", "байтів"][ukrainian_form(whole)],
                SizeUnit::Kilobytes => "КБ",
                SizeUnit::Megabytes => "МБ",
                SizeUnit::Gigabytes => "ГБ",
            };
            if tenths == 0 {
                format!("{whole} {name}")
            } else {
                format!("{whole},{tenths} {name}")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ukrainian_tells_one_from_a_few_and_from_many() {
        for (count, form) in [
            (0, 2),
            (1, 0),
            (2, 1),
            (4, 1),
            (5, 2),
            (11, 2),
            (12, 2),
            (21, 0),
            (22, 1),
            (111, 2),
        ] {
            assert_eq!(ukrainian_form(count), form, "{count}");
        }
    }
}
