//! How far answers agree with what a person read in the source.

#[cfg(test)]
#[path = "scoring_tests.rs"]
mod tests;

use std::collections::BTreeMap;

use serde::Serialize;

use super::examples::{Around, Example};
use super::reply::{Reply, Told};

/// How many of the first definitions a search is judged by.
pub const MOST_ROOTS: usize = 5;

/// What came of all questions together. A later run is compared by the lists: two changes that make
/// up for each other move no share.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Scores {
    /// The questions for what stands around a definition, by what of it was compared.
    pub around: Vec<Group>,
    /// The questions for types.
    pub types: Types,
    /// The questions in words.
    pub searches: Searches,
    /// What was told as proven and is no part of the answer. Each of them is a false proof.
    pub proven_wrong: Vec<Finding>,
    /// What was told as proven and belongs to the answer, though the code does not prove it.
    pub proven_open: Vec<Finding>,
    /// Everything that was told and is no part of the answer.
    pub wrong: Vec<Finding>,
    /// What belongs to the answer and was not told.
    pub missed: Vec<Finding>,
    /// The questions that lead to no definition, or to several. All that belongs to their answers
    /// counts as missed.
    pub without_start: Vec<String>,
    /// The questions that a limit of time ended. They count nowhere else.
    pub out_of_time: Vec<String>,
}

/// What came of the questions that compare the same.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Group {
    /// What was compared.
    #[serde(flatten)]
    pub around: Around,
    /// How many questions there are.
    pub questions: u32,
    /// How many definitions belong to their answers.
    pub expected: u32,
    /// How many were told, without those that are right to tell and right to leave out.
    pub told: u32,
    /// How many of those belong to the answers.
    pub right: u32,
    /// How many of those do not.
    pub wrong: u32,
    /// How many belong to the answers and were not told.
    pub missed: u32,
    /// Which share of what was told is right; none when nothing was told.
    pub precision: Option<f64>,
    /// Which share of what belongs to the answers was told; none when nothing does.
    pub recall: Option<f64>,
}

/// A definition in the answer to a question.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Finding {
    /// The id of the question.
    pub id: String,
    /// The definition, as the answer or the label names it.
    pub definition: String,
}

/// What came of the questions for types. One is right when exactly the expected types were told.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Types {
    /// How many questions there are.
    pub questions: u32,
    /// How many of them are right.
    pub right: u32,
    /// Which share that is; none without a question.
    pub share: Option<f64>,
}

/// What came of the questions in words.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Searches {
    /// How many questions there are.
    pub questions: u32,
    /// How many of them have an expected definition among the first ones.
    pub found: u32,
    /// Which share that is; none without a question.
    pub share: Option<f64>,
    /// Where each of them has it.
    pub places: Vec<Placed>,
}

/// Where a search has the definition that is looked for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Placed {
    /// The id of the question.
    pub id: String,
    /// The place of the first expected definition, from one; none when it is not among the first
    /// ones.
    pub place: Option<usize>,
}

/// One answer held against its labels.
#[derive(Debug, PartialEq, Eq)]
struct Score {
    right: u32,
    wrong: Vec<String>,
    missed: Vec<String>,
    proven_wrong: Vec<String>,
    proven_open: Vec<String>,
}

impl Scores {
    /// Holds every reply against its example.
    pub fn of<'a>(replies: impl IntoIterator<Item = (&'a Example, Reply)>) -> Self {
        let mut scores = Self::default();
        let mut groups = BTreeMap::new();
        for (example, reply) in replies {
            scores.add(example, reply, &mut groups);
        }
        let shares = |(_, group): (_, Group)| Group {
            precision: share(group.right, group.told),
            recall: share(group.right, group.expected),
            ..group
        };
        scores.around = groups.into_iter().map(shares).collect();
        scores.types.share = share(scores.types.right, scores.types.questions);
        scores.searches.share = share(scores.searches.found, scores.searches.questions);
        scores
    }

    fn add(&mut self, example: &Example, reply: Reply, groups: &mut BTreeMap<Around, Group>) {
        let (around, told) = match reply {
            Reply::Around(around, told) => (around, told),
            Reply::NoStart(around) => {
                self.without_start.push(example.id.clone());
                (around, Told::new())
            }
            Reply::Types(told) => {
                let score = Score::of(example, &told);
                self.types.questions += 1;
                self.types.right += u32::from(score.wrong.is_empty() && score.missed.is_empty());
                self.list(example, score);
                return;
            }
            Reply::Roots(roots) => {
                let is_expected = |root: &String| example.expects(root).is_some();
                let place = roots.iter().take(MOST_ROOTS).position(is_expected);
                self.searches.questions += 1;
                self.searches.found += u32::from(place.is_some());
                self.searches.places.push(Placed {
                    id: example.id.clone(),
                    place: place.map(|place| place + 1),
                });
                return;
            }
            Reply::OutOfTime => {
                self.out_of_time.push(example.id.clone());
                return;
            }
        };
        let score = Score::of(example, &told);
        let group = groups.entry(around).or_insert_with(|| Group::new(around));
        group.questions += 1;
        group.expected += count(&example.expected);
        group.told += score.right + count(&score.wrong);
        group.right += score.right;
        group.wrong += count(&score.wrong);
        group.missed += count(&score.missed);
        self.list(example, score);
    }

    fn list(&mut self, example: &Example, score: Score) {
        for (list, definitions) in [
            (&mut self.wrong, score.wrong),
            (&mut self.missed, score.missed),
            (&mut self.proven_wrong, score.proven_wrong),
            (&mut self.proven_open, score.proven_open),
        ] {
            list.extend(definitions.into_iter().map(|definition| Finding {
                id: example.id.clone(),
                definition,
            }));
        }
    }
}

impl Group {
    const fn new(around: Around) -> Self {
        Self {
            around,
            questions: 0,
            expected: 0,
            told: 0,
            right: 0,
            wrong: 0,
            missed: 0,
            precision: None,
            recall: None,
        }
    }
}

impl Score {
    fn of(example: &Example, told: &Told) -> Self {
        let mut score = Self {
            right: 0,
            wrong: Vec::new(),
            missed: Vec::new(),
            proven_wrong: Vec::new(),
            proven_open: Vec::new(),
        };
        for (address, is_told_proven) in told {
            if let Some(is_proven) = example.expects(address) {
                score.right += 1;
                if *is_told_proven && !is_proven {
                    score.proven_open.push(address.clone());
                }
            } else if !example.tolerated.iter().any(|one| one.is(address)) {
                score.wrong.push(address.clone());
                if *is_told_proven {
                    score.proven_wrong.push(address.clone());
                }
            }
        }
        for one in &example.expected {
            if !told.keys().any(|address| one.definition.is(address)) {
                score.missed.push(one.definition.to_string());
            }
        }
        score
    }
}

impl Example {
    /// Whether the code proves that this definition belongs to the answer; none when it does not
    /// belong to it.
    fn expects(&self, address: &str) -> Option<bool> {
        let one = self.expected.iter().find(|one| one.definition.is(address));
        one.map(|one| one.proven)
    }
}

fn count<T>(all: &[T]) -> u32 {
    u32::try_from(all.len()).unwrap_or(u32::MAX)
}

fn share(part: u32, of: u32) -> Option<f64> {
    (of > 0).then(|| f64::from(part) / f64::from(of))
}
