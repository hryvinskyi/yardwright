//! The table of runs changed key by key, so that the comments, the order and everything the change is
//! not about stay as the person wrote them.

use std::collections::{BTreeMap, BTreeSet};

use toml_edit::{DocumentMut, Item, Key, Value};

use yw_domain::run::agents::{AgentWord, ProfileName};
use yw_domain::run::setup::{
    BranchPrefix, ProgramId, RunRole, RunSetup, SetAgent, SetProgram, TemplateUse, WantedAgent,
    WantedProfile, WantedRole, WantedSetup,
};
use yw_settings_text::Place;

use super::works::HandedOn;
use super::{ENVIRONMENT, LIMIT, TOOL_SERVERS, options_of};

/// Has the `document` that says `setup` say what is `wanted`; `None` when it holds no table of runs.
pub(super) fn edit(
    document: &mut DocumentMut,
    setup: &RunSetup,
    wanted: &WantedSetup,
    base: Option<&str>,
    handed: &HandedOn<'_>,
) -> Option<()> {
    let mut run = Place::of(document.as_table_mut().get_mut("run")?)?;

    let roles = [
        (
            RunRole::Implementer,
            &setup.implementer,
            &wanted.implementer,
        ),
        (RunRole::Reviewer, &setup.reviewer, &wanted.reviewer),
    ];
    for (role, set, wanted) in roles {
        if let Some(wanted) = wanted {
            put_agent(&mut run, role, Some(set), wanted, Unnamed::Absent);
        }
    }
    put_profiles(&mut run, setup, &wanted.profiles, handed);
    if let Some(pipeline) = &wanted.pipeline
        && setup.pipeline.as_ref() != Some(pipeline)
    {
        run.set("pipeline", pipeline.as_str());
    }
    if let Some(base) = base {
        run.set("base", base);
    }
    if setup.branch_prefix != wanted.branch_prefix {
        let prefix = wanted.branch_prefix.as_ref().map(BranchPrefix::as_str);
        run.set_or_take("branch_prefix", prefix);
    }
    let (is, wanted) = (&setup.pull_request, &wanted.pull_request);
    if is.describe != wanted.describe {
        run.set("describe", wanted.describe);
    }
    if is.draft != wanted.draft {
        run.or_new("pull_request")?.set("draft", wanted.draft);
    }
    if is.template != wanted.template {
        let template = match wanted.template {
            TemplateUse::None => Value::from(false),
            TemplateUse::Repository => Value::from(true),
            TemplateUse::Own => Value::from("own"),
        };
        run.or_new("pull_request")?.set("template", template);
    }
    Some(())
}

/// How a table says that a role has an agent of which nothing is named.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Unnamed {
    /// By saying nothing: every run has both roles.
    Absent,
    /// By an empty table of options: a profile that says nothing leaves the role as it is.
    Empty,
}

/// Has the table `at` give `role` the agent that is `wanted`, where it gave it the one that is `set`.
fn put_agent(
    at: &mut Place<'_>,
    role: RunRole,
    set: Option<&SetAgent>,
    wanted: &WantedAgent,
    unnamed: Unnamed,
) {
    if set.is_some_and(|set| super::is_agent(set, wanted)) {
        return;
    }
    let program = wanted.program.as_ref().map(ProgramId::as_str);
    if set.is_none_or(|set| match &set.program {
        SetProgram::Named(set) => program != Some(set.as_str()),
        SetProgram::Any => program.is_some(),
        SetProgram::Unknown => true,
    }) {
        at.set_or_take(role.as_str(), program);
    }
    let options = options_of(role);
    let words = [
        (
            "model",
            set.and_then(|set| set.model.as_ref()),
            &wanted.model,
        ),
        (
            "reasoning_effort",
            set.and_then(|set| set.effort.as_ref()),
            &wanted.effort,
        ),
    ];
    for (key, set, wanted) in words {
        match wanted.as_ref().map(AgentWord::as_str) {
            wanted if wanted == set.map(AgentWord::as_str) => {}
            Some(word) => {
                if let Some(mut options) = at.or_new(options) {
                    options.set(key, word);
                }
            }
            None => {
                if let Some(mut options) = at.at(options) {
                    options.take(key);
                }
            }
        }
    }
    if at.at(options).is_none_or(|options| options.is_empty()) {
        at.take(options);
        if program.is_none() && unnamed == Unnamed::Empty {
            let empty = at.empty();
            at.put(&Key::new(options), empty);
        }
    }
}

/// Has the table `run` hold the profiles that are `wanted`, and no other, with what is `handed` on to
/// their agents.
fn put_profiles(
    run: &mut Place<'_>,
    setup: &RunSetup,
    wanted: &[WantedProfile],
    handed: &HandedOn<'_>,
) {
    let stay = wanted
        .iter()
        .filter(|profile| profile.was.as_ref() == Some(&profile.name));
    if wanted.len() != setup.profiles.len() || stay.count() != wanted.len() {
        name_profiles(run, wanted);
    }
    let [does, reviews] =
        [RunRole::Implementer, RunRole::Reviewer].map(|role| rest_of_usual(run, role));
    let Some(mut profiles) = run.at("profiles") else {
        return;
    };
    for profile in wanted {
        let Some(mut table) = profiles.at(profile.name.as_str()) else {
            continue;
        };
        let was = profile.was.as_ref().and_then(|was| setup.profiles.get(was));
        let roles = [
            (
                RunRole::Implementer,
                was.and_then(|was| was.implementer.as_ref()),
                &profile.implementer,
                &does,
            ),
            (
                RunRole::Reviewer,
                was.and_then(|was| was.reviewer.as_ref()),
                &profile.reviewer,
                &reviews,
            ),
        ];
        for (role, set, agent, usual) in roles {
            match agent {
                WantedRole::Kept => {}
                WantedRole::Left => {
                    table.take(role.as_str());
                    table.take(options_of(role));
                }
                WantedRole::Agent(agent) => {
                    put_agent(&mut table, role, set, agent, Unnamed::Empty);
                    if set.is_some() {
                        continue;
                    }
                    for key in handed.to(profile, role) {
                        if let Some(item) = usual.get(key)
                            && let Some(mut options) = table.or_new(options_of(role))
                        {
                            options.put(&Key::new(key), item.clone());
                        }
                    }
                }
            }
        }
    }
}

/// What the table `run` says of the usual agent of `role` beside the setup, by its keys.
fn rest_of_usual(run: &mut Place<'_>, role: RunRole) -> BTreeMap<&'static str, Item> {
    let Some(mut options) = run.at(options_of(role)) else {
        return BTreeMap::new();
    };
    let keys = [LIMIT, ENVIRONMENT, TOOL_SERVERS].into_iter();
    keys.filter_map(|key| {
        let mut item = copy_of(options.item(key)?);
        if let Some(value) = item.as_value_mut() {
            value.decor_mut().clear();
        }
        Some((key, item))
    })
    .collect()
}

/// Has the table `run` hold one table for each name that is `wanted`, made of the profile it was: that
/// table itself, for the one that stays or else for the first that is made of it, and a copy for each
/// other.
fn name_profiles(run: &mut Place<'_>, wanted: &[WantedProfile]) {
    let Some(mut profiles) = run.or_new("profiles") else {
        return;
    };
    let keys = profiles.keys();
    let had: Vec<(Key, Item)> = keys.iter().filter_map(|key| profiles.take(key)).collect();
    let is_made_of = |profile: &WantedProfile, name: &str| {
        profile.was.as_ref().map(ProfileName::as_str) == Some(name)
    };
    let mut placed = BTreeSet::new();
    for (key, item) in &had {
        let was = key.get();
        let mut heirs = wanted.iter().filter(|profile| is_made_of(profile, was));
        let first = heirs.clone().next();
        let stays = heirs.find(|profile| profile.name.as_str() == was);
        if let Some(heir) = stays.or(first) {
            let name = heir.name.as_str();
            let mut new = if name == was {
                key.clone()
            } else {
                Key::new(name)
            };
            *new.leaf_decor_mut() = key.leaf_decor().clone();
            *new.dotted_decor_mut() = key.dotted_decor().clone();
            profiles.put(&new, item.clone());
            placed.insert(name);
        }
    }
    for profile in wanted {
        let name = profile.name.as_str();
        if placed.contains(name) {
            continue;
        }
        let of = had
            .iter()
            .find(|(key, _)| is_made_of(profile, key.get()))
            .map(|(_, item)| copy_of(item));
        let new = of.unwrap_or_else(|| profiles.empty());
        profiles.put(&Key::new(name), new);
    }
    if profiles.is_empty() {
        run.take("profiles");
    }
}

/// A copy of `item` that stands after everything else in its table. What is written above the first
/// one is about that one.
fn copy_of(item: &Item) -> Item {
    let mut copy = item.clone();
    if let Item::Table(table) = &mut copy {
        table.decor_mut().clear();
    }
    leave_place(&mut copy);
    copy
}

fn leave_place(item: &mut Item) {
    if let Item::Table(table) = item {
        table.set_position(None);
        for (_, item) in table.iter_mut() {
            leave_place(item);
        }
    }
}
