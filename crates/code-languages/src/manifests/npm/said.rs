//! Where names lead of which a manifest or a configuration speaks.
//!
//! Of all entries that speak of a name only the one that says the most of it counts, also when it
//! leads nowhere or is not understood.

use std::collections::BTreeSet;

use yw_code_model::names::Directory;
use yw_code_model::packages::ReachedNames;

use super::modules::{Modules, segments};
use crate::manifests::paths::resolved;

/// Any ending that no entry writes. No name ends so.
const ANOTHER_ENDING: &str = "*";

/// What an entry says of one name, or of all names behind one.
pub(super) struct Said {
    pub(super) prefix: Vec<String>,
    pub(super) names: ReachedNames,
    /// What its names are written with at their end. The names of modules have no ending here, so that
    /// it is not known of any of them whether the entry speaks of it. Empty when they need none.
    pub(super) ending: String,
    /// Whether the same names may be written with the ending of a file as well: a pattern hands it on to
    /// what it leads to, and one name is known here by the same parts then.
    pub(super) takes_endings: bool,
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
    /// that name alone, or it speaks of all names behind a longer beginning. One whose names have an
    /// ending may not speak of the name at all.
    fn is_more_exact(&self, other: &[String], name: &[String]) -> bool {
        if !self.ending.is_empty() {
            return false;
        }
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
    close_unsure(modules, &mut said);
    for pattern in unread {
        let closed = closed_by(modules, pattern, &said);
        // One of the same names that is still there has an ending, and does not say where they lead
        // without it.
        said.retain(|one| {
            let is_it = |name: &Said| name.prefix == one.prefix && name.names == one.names;
            !closed.iter().any(is_it)
        });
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

/// Takes from the entries for the same names where they lead, when the names lead to something else as
/// soon as they are written with another ending or with none.
fn close_unsure(modules: &Modules<'_>, said: &mut [Said]) {
    let endings = said.iter().map(|one| one.ending.as_str());
    let endings: BTreeSet<&str> = endings.chain([ANOTHER_ENDING]).collect();
    let unsure = said.iter().filter(|one| {
        // The name of the package itself has no ending, whatever the entry says of its first file.
        let is_of_package = one.prefix.is_empty() && one.is_of_one();
        // A pattern without an ending takes a name however it is written.
        let takes_every_ending = one.ending.is_empty() && !one.is_of_one();
        let mut others = endings.iter().filter(|ending| {
            **ending != one.ending && (**ending != ANOTHER_ENDING || one.takes_endings)
        });
        !is_of_package
            && !takes_every_ending
            && others.any(|ending| leads_elsewhere(modules, one, ending, said))
    });
    let unsure: Vec<_> = unsure
        .map(|one| (one.prefix.clone(), one.is_of_one()))
        .collect();
    for one in said {
        let is_unsure = |(prefix, is_of_one): &(Vec<String>, bool)| {
            one.prefix == *prefix && one.is_of_one() == *is_of_one
        };
        if unsure.iter().any(is_unsure) {
            one.leads.clear();
        }
    }
}

/// Whether the names of an entry lead to something else when they are written with this ending. An
/// entry for just these names says so also when it leads nowhere, one around them only where something
/// stands.
fn leads_elsewhere(modules: &Modules<'_>, own: &Said, ending: &str, said: &[Said]) -> bool {
    let is_beside = |one: &&Said| {
        one.ending == ending && one.prefix == own.prefix && one.is_of_one() == own.is_of_one()
    };
    let mut beside = said.iter().filter(is_beside).peekable();
    if beside.peek().is_some() {
        return beside.any(|one| one.leads != own.leads);
    }
    // A pattern without an ending takes a name that is written with one too.
    let taking = said
        .iter()
        .filter(|one| one.ending == ending || one.ending.is_empty());
    let mut around = nearest(taking, |prefix| {
        let is_shorter = prefix.len() < own.prefix.len();
        (is_shorter || !own.is_of_one()) && own.prefix.starts_with(prefix)
    });
    let is_handed_on = !around.iter().any(|one| one.ending == ending);
    around.retain(|one| {
        if is_handed_on {
            one.takes_endings
        } else {
            one.ending == ending
        }
    });
    let mut there = led_around(around, &own.prefix);
    if is_handed_on && own.is_of_one() {
        // What it leads to has an ending then, and it is not one that an entry for this name writes.
        let same = said
            .iter()
            .filter(|one| one.is_of_one() && one.prefix == own.prefix);
        let written: BTreeSet<&str> = same.map(|one| one.ending.as_str()).collect();
        there.retain(|directory| {
            let mut endings = modules.endings(directory);
            endings.any(|ending| !written.contains(ending))
        });
    } else {
        there.retain(|directory| is_there(modules, directory, own.is_of_one()));
    }
    !there.is_empty() && there != own.leads
}

/// Where these entries around a name lead it.
fn led_around(around: Vec<&Said>, name: &[String]) -> Vec<Directory> {
    let there = around.into_iter().flat_map(|one| {
        let rest = name.iter().skip(one.prefix.len());
        let rest = rest.cloned().collect::<Vec<_>>().join("/");
        let leads = one.leads.iter();
        leads.filter_map(move |directory| resolved(directory, &rest))
    });
    there.collect()
}

/// Whether something stands where a name leads: a module when just this name is asked for, and otherwise
/// anything in the directory of the names behind it.
fn is_there(modules: &Modules<'_>, directory: &Directory, is_of_one: bool) -> bool {
    if is_of_one {
        modules.is_module(directory)
    } else {
        modules.has_files(directory)
    }
}

/// The names that a pattern takes from the other entries. These are the modules that it describes
/// where the nearest entry for many names leads. When that entry has a shorter prefix, and the pattern
/// may lead somewhere, they are all names behind the prefix of the pattern.
fn closed_by(modules: &Modules<'_>, pattern: &Unread, said: &[Said]) -> Vec<Said> {
    let nearest = nearest(said.iter(), |prefix| pattern.prefix.starts_with(prefix));
    let is_beside = nearest
        .first()
        .is_some_and(|one| one.prefix == pattern.prefix);
    if !is_beside && !pattern.is_closed {
        return vec![Said {
            prefix: pattern.prefix.clone(),
            names: ReachedNames::Inside,
            ending: String::new(),
            takes_endings: true,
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
            ending: String::new(),
            takes_endings: true,
            leads: Vec::new(),
        })
        .collect()
}

/// The entries for all names behind a prefix that is asked for, those with the longest one.
fn nearest<'s>(
    said: impl Iterator<Item = &'s Said>,
    is_asked: impl Fn(&[String]) -> bool,
) -> Vec<&'s Said> {
    let mut asked: Vec<&Said> = said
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
    let name = &closed.prefix;
    let around = nearest(said.iter(), |prefix| {
        prefix.len() < name.len() && name.starts_with(prefix)
    });
    let mut there = led_around(around, name);
    there.retain(|directory| is_there(modules, directory, !is_of_one));
    there
        .into_iter()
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
