//! Which paragraph of a text is which of the next one.

use std::collections::{BTreeSet, HashMap, VecDeque};
use std::ops::Range;

use crate::lines::hunks;
use crate::note::Note;
use crate::paragraph::{Fingerprint, Paragraph, ParagraphKind};

/// A paragraph of two texts, by its number in each.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Pair {
    /// It says the same, and stands where it stood.
    Same {
        old: usize,
        new: usize,
    },
    /// It says the same in another place.
    Moved {
        old: usize,
        new: usize,
    },
    /// It stands where it stood, and says something else.
    Changed {
        old: usize,
        new: usize,
    },
    Added(usize),
    Gone(usize),
}

/// The most neighbours of a paragraph that are looked at for what became of it.
const NEIGHBOURS: usize = 32;

/// How alike two paragraphs are that are one, of 100.
const ALIKE: usize = 40;

/// Which paragraph of `old` is which of `new`, by the order of `new`, and then those that are gone.
pub fn paired((old_text, old): (&str, &Note), (new_text, new): (&str, &Note)) -> Vec<Pair> {
    let mut numbers = HashMap::new();
    let mut numbered = |paragraphs: &[Paragraph]| -> Vec<usize> {
        let number = |paragraph: &Paragraph| {
            let next = numbers.len();
            *numbers.entry(paragraph.fingerprint).or_insert(next)
        };
        paragraphs.iter().map(number).collect()
    };
    let hunks = hunks(&numbered(&old.paragraphs), &numbered(&new.paragraphs));
    let mut was_of: Vec<Option<Pair>> = Vec::with_capacity(new.paragraphs.len());
    let mut at = 0;
    for hunk in &hunks {
        let same = (at..hunk.old.start).zip(was_of.len()..hunk.new.start);
        was_of.extend(same.map(|(old, new)| Some(Pair::Same { old, new })));
        was_of.resize(hunk.new.end, None);
        at = hunk.old.end;
    }
    let same = (at..old.paragraphs.len()).zip(was_of.len()..new.paragraphs.len());
    was_of.extend(same.map(|(old, new)| Some(Pair::Same { old, new })));

    let mut gone: BTreeSet<usize> = hunks.iter().flat_map(|hunk| hunk.old.clone()).collect();
    let mut by_print: HashMap<Fingerprint, VecDeque<usize>> = HashMap::new();
    for &number in &gone {
        if let Some(paragraph) = old.paragraphs.get(number) {
            by_print
                .entry(paragraph.fingerprint)
                .or_default()
                .push_back(number);
        }
    }
    for (new, (paragraph, pair)) in new.paragraphs.iter().zip(&mut was_of).enumerate() {
        if pair.is_none()
            && let Some(old) = by_print
                .get_mut(&paragraph.fingerprint)
                .and_then(VecDeque::pop_front)
        {
            gone.remove(&old);
            *pair = Some(Pair::Moved { old, new });
        }
    }
    for hunk in &hunks {
        let left: Vec<_> = gone.range(hunk.old.clone()).copied().collect();
        let came: Vec<_> = open_in(&was_of, &hunk.new);
        let words = |text, paragraphs: &[Paragraph], numbers: &[usize]| -> Vec<Words> {
            let paragraphs = numbers.iter().filter_map(|&number| paragraphs.get(number));
            paragraphs
                .map(|paragraph| Words::of(text, paragraph))
                .collect()
        };
        let (left_words, came_words) = (
            words(old_text, &old.paragraphs, &left),
            words(new_text, &new.paragraphs, &came),
        );
        for (left_at, came_at) in alike(&left_words, &came_words) {
            if let (Some(&old), Some(&new)) = (left.get(left_at), came.get(came_at))
                && let Some(pair) = was_of.get_mut(new)
            {
                gone.remove(&old);
                *pair = Some(Pair::Changed { old, new });
            }
        }
    }
    let pairs = was_of.into_iter().enumerate();
    pairs
        .map(|(new, pair)| pair.unwrap_or(Pair::Added(new)))
        .chain(gone.into_iter().map(Pair::Gone))
        .collect()
}

fn open_in(pairs: &[Option<Pair>], range: &Range<usize>) -> Vec<usize> {
    range
        .clone()
        .filter(|&at| matches!(pairs.get(at), Some(None)))
        .collect()
}

/// Pairs of the most alike, each paragraph in one of them at most.
fn alike(old: &[Words], new: &[Words]) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    for (at, words) in old.iter().enumerate() {
        // The neighbours of where it would stand if all grew evenly.
        let middle = at * new.len() / old.len().max(1);
        let from = middle.saturating_sub(NEIGHBOURS / 2);
        for (other, candidate) in new.iter().enumerate().skip(from).take(NEIGHBOURS) {
            let likeness = words.likeness(candidate);
            if likeness >= ALIKE {
                found.push((likeness, at, other));
            }
        }
    }
    found.sort_by_key(|&(likeness, at, other)| {
        (std::cmp::Reverse(likeness), at.abs_diff(other), at)
    });
    let (mut taken, mut given) = (BTreeSet::new(), BTreeSet::new());
    let mut pairs = Vec::new();
    for (_, at, other) in found {
        if !taken.contains(&at) && !given.contains(&other) {
            taken.insert(at);
            given.insert(other);
            pairs.push((at, other));
        }
    }
    pairs
}

/// The words of a paragraph in the order of the alphabet, each as often as it stands there.
struct Words {
    kind: ParagraphKind,
    all: Vec<String>,
}

impl Words {
    fn of(text: &str, paragraph: &Paragraph) -> Self {
        let words = paragraph
            .span
            .of(text)
            .split(|sign: char| !sign.is_alphanumeric());
        let mut all: Vec<_> = words
            .filter(|word| !word.is_empty())
            .map(str::to_lowercase)
            .collect();
        all.sort_unstable();
        Self {
            kind: paragraph.kind,
            all,
        }
    }

    /// How many of all words both have, of 100.
    fn likeness(&self, other: &Self) -> usize {
        let count = self.all.len() + other.all.len();
        if self.kind != other.kind || count == 0 {
            return 0;
        }
        let mut both = 0;
        let mut others = other.all.iter().peekable();
        for word in &self.all {
            while others.next_if(|other| *other < word).is_some() {}
            both += usize::from(others.next_if(|other| *other == word).is_some());
        }
        both * 200 / count
    }
}

#[cfg(test)]
#[path = "pair_tests.rs"]
mod tests;
