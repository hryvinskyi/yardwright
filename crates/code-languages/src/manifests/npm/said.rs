//! Where names lead of which a manifest or a configuration speaks.
//!
//! Of all entries that speak of a name only the one that says the most of it counts, also when it
//! leads nowhere or is not understood.

use yw_code_model::names::Directory;
use yw_code_model::packages::ReachedNames;

use super::modules::{Modules, segments};
use crate::manifests::paths::resolved;

/// What an entry says of one name, or of all names behind one.
pub(super) struct Said {
    pub(super) prefix: Vec<String>,
    pub(super) names: ReachedNames,
    /// The modules or the directories that it leads to; none when it leads nowhere.
    pub(super) leads: Vec<Directory>,
}

/// A pattern that takes a name apart in the middle of a part, so that it is not known where the names
/// lead that it describes.
pub(super) struct Unread {
    /// The names of the directories in front of its first `*`.
    prefix: Vec<String>,
    /// What it says of the names behind these.
    rest: String,
    /// Whether it is known at least that they lead nowhere.
    is_closed: bool,
}

/// Names and the place that they lead to.
pub(super) struct Led {
    pub(super) prefix: Vec<String>,
    pub(super) names: ReachedNames,
    pub(super) directory: Directory,
}

impl Said {
    const fn is_of_one(&self) -> bool {
        match self.names {
            ReachedNames::Itself => true,
            ReachedNames::Everything | ReachedNames::Inside | ReachedNames::Nothing => false,
        }
    }

    /// Whether it says more of a name than a pattern whose own names stand behind `other`: it is of
    /// that name alone, or it speaks of all names behind a longer beginning.
    fn is_more_exact(&self, other: &[String], name: &[String]) -> bool {
        match self.names {
            ReachedNames::Itself => self.prefix == name,
            ReachedNames::Everything | ReachedNames::Inside | ReachedNames::Nothing => {
                self.prefix.len() > other.len()
                    && self.prefix.len() < name.len()
                    && name.starts_with(&self.prefix)
            }
        }
    }
}

impl Unread {
    pub(super) fn of(pattern: &str, is_closed: bool) -> Self {
        let above = pattern.split('*').next().unwrap_or_default();
        let depth = above.matches('/').count();
        let mut parts = pattern.splitn(depth + 1, '/');
        let prefix = parts.by_ref().take(depth).flat_map(segments).collect();
        Self {
            prefix,
            rest: parts.next().unwrap_or_default().to_owned(),
            is_closed,
        }
    }
}

/// Where the names lead that these entries speak of, in the order of the entries. A name that leads
/// nowhere has the directory of its package.
pub(super) fn led(
    modules: &Modules<'_>,
    package: &Directory,
    mut said: Vec<Said>,
    unread: &[Unread],
) -> Vec<Led> {
    for pattern in unread {
        let closed = closed_by(modules, pattern, &said);
        said.extend(closed);
    }
    let mut found = Vec::new();
    for one in &said {
        let leads = one.leads.iter().map(|directory| Led {
            prefix: one.prefix.clone(),
            names: one.names,
            directory: directory.clone(),
        });
        found.extend(leads);
        // Without a prefix there is no other entry whose names it could take.
        if one.leads.is_empty() && !one.prefix.is_empty() {
            found.push(Led {
                prefix: one.prefix.clone(),
                names: ReachedNames::Nothing,
                directory: package.clone(),
            });
            found.extend(left_open(modules, one, &said));
        }
    }
    found
}

/// The names that a pattern takes from the other entries. These are the modules that it describes
/// where the nearest entry for many names leads. When that entry has a shorter prefix, and the pattern
/// may lead somewhere, they are all names behind the prefix of the pattern.
fn closed_by(modules: &Modules<'_>, pattern: &Unread, said: &[Said]) -> Vec<Said> {
    let nearest = nearest(said, |prefix| pattern.prefix.starts_with(prefix));
    let is_beside = nearest
        .first()
        .is_some_and(|one| one.prefix == pattern.prefix);
    if !is_beside && !pattern.is_closed {
        return vec![Said {
            prefix: pattern.prefix.clone(),
            names: ReachedNames::Inside,
            leads: Vec::new(),
        }];
    }
    let described = nearest.into_iter().flat_map(|one| {
        let above = pattern.prefix.iter().skip(one.prefix.len()).cloned();
        let parts: Vec<String> = above.chain([pattern.rest.clone()]).collect();
        let own = parts.join("/");
        let leads = one.leads.iter();
        let inside = leads.flat_map(move |directory| modules.described(directory, &own));
        inside.map(|inside| [one.prefix.as_slice(), &inside].concat())
    });
    described
        .filter(|name| {
            !said
                .iter()
                .any(|one| one.is_more_exact(&pattern.prefix, name))
        })
        .map(|prefix| Said {
            prefix,
            names: ReachedNames::Itself,
            leads: Vec::new(),
        })
        .collect()
}

/// The entries for all names behind a prefix that is asked for, those with the longest one.
fn nearest(said: &[Said], is_asked: impl Fn(&[String]) -> bool) -> Vec<&Said> {
    let asked = said.iter();
    let mut asked: Vec<&Said> = asked
        .filter(|one| !one.is_of_one() && is_asked(&one.prefix))
        .collect();
    let longest = asked.iter().map(|one| one.prefix.len()).max();
    asked.retain(|one| Some(one.prefix.len()) == longest);
    asked
}

/// The names that an entry which leads nowhere does not speak of, although they begin like its own:
/// those behind the one name, or the name itself in front of all that are behind it. They lead where
/// the next entry says that speaks of them.
fn left_open(modules: &Modules<'_>, closed: &Said, said: &[Said]) -> Vec<Led> {
    let is_of_one = closed.is_of_one();
    let is_said = |one: &Said| one.prefix == closed.prefix && one.is_of_one() != is_of_one;
    if said.iter().any(is_said) {
        return Vec::new();
    }
    let around = nearest(said, |prefix| {
        prefix.len() < closed.prefix.len() && closed.prefix.starts_with(prefix)
    });
    let there = around.into_iter().flat_map(|one| {
        let rest = closed.prefix.iter().skip(one.prefix.len());
        let rest = rest.cloned().collect::<Vec<_>>().join("/");
        let leads = one.leads.iter();
        leads.filter_map(move |directory| resolved(directory, &rest))
    });
    let there = there.filter(|directory| {
        if is_of_one {
            modules.has_files(directory)
        } else {
            modules.is_module(directory)
        }
    });
    there
        .map(|directory| Led {
            prefix: closed.prefix.clone(),
            names: if is_of_one {
                ReachedNames::Inside
            } else {
                ReachedNames::Itself
            },
            directory,
        })
        .collect()
}
