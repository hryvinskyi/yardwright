//! What agents are given changed in the table of runs. A key that is to go is cut out of the text first, so
//! that another one can take its name.

use std::collections::BTreeSet;

use toml_edit::{Array, DocumentMut, Value};

use yw_domain::run::commands::WantedRow;
use yw_domain::run::tools::{
    AgentPlace, AgentVariable, ServerHeader, ServerIs, ToolServer, ToolServerName, WantedTools,
    WantedVariable,
};
use yw_settings_text::Place;

use super::{Given, Says};
use crate::run_rows::{Gone, NamedText, put_names, put_rows, put_texts, take_out};
use crate::setup::{ENVIRONMENT, TOOL_SERVERS, options_of};

const NAME: &str = "name";
const COMMAND: &str = "command";
const ARGUMENTS: &str = "arguments";
const URL: &str = "url";
const HEADERS: &str = "headers";
const PROFILES: &str = "profiles";

/// What is to be another for an agent.
struct AgentChange<'a> {
    agent: &'a AgentPlace,
    given: &'a Given,
    /// Its variables; `None` where they stay.
    environment: Option<&'a [WantedRow<WantedVariable>]>,
    /// Its tool servers; `None` where they stay.
    servers: Option<&'a [ToolServerName]>,
}

/// Has the `document`, which `says` this, say what is `wanted`; `None` when it holds no table of runs, or
/// something of it in a form that nobody can change alone.
pub(super) fn edit(document: &mut DocumentMut, says: &Says, wanted: &WantedTools) -> Option<()> {
    let servers = wanted.servers();
    let servers = servers.filter(|rows| !says.has_servers(rows.iter().map(|row| &row.is)));
    let agents = wanted.agents().iter().filter_map(|wanted| {
        let given = says.agents.get(&wanted.agent)?;
        let environment = wanted.environment.as_deref();
        let servers = wanted.servers.as_deref();
        Some(AgentChange {
            agent: &wanted.agent,
            given,
            environment: environment.filter(|rows| !given.has_variables(rows)),
            servers: servers.filter(|names| given.servers != **names),
        })
    });
    let agents: Vec<_> = agents
        .filter(|change| change.environment.is_some() || change.servers.is_some())
        .collect();

    let gone = without_keys(&mut run(document)?, says, servers, &agents)?;
    take_out(document, &gone)?;
    let gone = with_texts(&mut run(document)?, says, servers, &agents)?;
    take_out(document, &gone)?;
    let gone = without_empty_options(&mut run(document)?, &agents)?;
    take_out(document, &gone)
}

fn run(document: &mut DocumentMut) -> Option<Place<'_>> {
    Place::of(document.as_table_mut().get_mut("run")?)
}

/// The way to the options of `agent`.
fn options(agent: &AgentPlace) -> Gone {
    let key = options_of(agent.role);
    match &agent.profile {
        Some(name) => Gone::key(PROFILES).then(name.as_str()).then(key),
        None => Gone::key(key),
    }
}

/// What `then` makes of the table that names `agent`.
fn at_agent<T>(
    run: &mut Place<'_>,
    agent: &AgentPlace,
    then: impl FnOnce(&mut Place<'_>) -> Option<T>,
) -> Option<T> {
    match &agent.profile {
        Some(name) => then(&mut run.or_new(PROFILES)?.or_new(name.as_str())?),
        None => then(run),
    }
}

/// The keys that are to go, without those that say nothing already. The lists among them are emptied, as what
/// is cut out has to be.
fn without_keys(
    run: &mut Place<'_>,
    says: &Says,
    servers: Option<&[WantedRow<ToolServer>]>,
    agents: &[AgentChange<'_>],
) -> Option<Vec<Gone>> {
    let mut gone = Vec::new();
    let made_of = servers.unwrap_or_default().iter();
    for (at, server) in made_of.filter_map(|row| Some((row.was?, &row.is))) {
        let mut row = Place::of(run.item(TOOL_SERVERS)?.get_mut(at)?)?;
        let way = Gone::key(TOOL_SERVERS).row(at);
        let keys: &[_] = match (&says.servers.get(at)?.is, &server.is) {
            (ServerIs::Program(was), ServerIs::Program(is))
                if is.arguments().is_empty() && !was.arguments().is_empty() =>
            {
                &[ARGUMENTS]
            }
            (ServerIs::Address(was), ServerIs::Address(is))
                if is.headers().is_empty() && !was.headers().is_empty() =>
            {
                &[HEADERS]
            }
            (ServerIs::Address(was), ServerIs::Address(is)) => {
                let stays = |header: &ServerHeader| {
                    let mut stay = is.headers().iter();
                    stay.any(|is| is.name() == header.name())
                };
                let names = was.headers().iter().filter(|header| !stays(header));
                gone.extend(names.map(|header| way.clone().then(HEADERS).then(header.name())));
                &[]
            }
            (ServerIs::Program(_), ServerIs::Program(_)) => &[],
            (ServerIs::Program(_), ServerIs::Address(_)) => &[COMMAND, ARGUMENTS],
            (ServerIs::Address(_), ServerIs::Program(_)) => &[URL, HEADERS],
        };
        for key in keys {
            gone.extend(empty(&mut row, key, &way)?);
        }
    }
    for change in agents {
        at_agent(run, change.agent, |table| {
            let Some(mut table) = table.at(options_of(change.agent.role)) else {
                return Some(());
            };
            let way = options(change.agent);
            match change.environment {
                Some([]) => gone.extend(empty(&mut table, ENVIRONMENT, &way)?),
                Some(rows) => {
                    let names = change.given.environment.names().enumerate();
                    let goes = names.filter(|(at, _)| rows.iter().all(|row| row.was != Some(*at)));
                    let way = way.clone().then(ENVIRONMENT);
                    gone.extend(goes.map(|(_, name)| way.clone().then(name.as_str())));
                }
                None => {}
            }
            if change.servers.is_some_and(<[_]>::is_empty) {
                gone.extend(empty(&mut table, TOOL_SERVERS, &way)?);
            }
            Some(())
        })?;
    }
    Some(gone)
}

/// What stands under `key` in the `table` to which this is the `way`, with nothing left in it when it is a
/// list; there is nothing to go where it has no such key.
fn empty(table: &mut Place<'_>, key: &str, way: &Gone) -> Option<Option<Gone>> {
    let Some(item) = table.item(key) else {
        return Some(None);
    };
    if item.is_array() {
        put_texts(table, key, &[])?;
    }
    Some(Some(way.clone().then(key)))
}

/// Has the table say all that is to be another, and gives the servers that are to go.
fn with_texts(
    run: &mut Place<'_>,
    says: &Says,
    servers: Option<&[WantedRow<ToolServer>]>,
    agents: &[AgentChange<'_>],
) -> Option<Vec<Gone>> {
    let mut gone = Vec::new();
    if let Some(rows) = servers {
        let made_of = rows.iter().map(|row| WantedRow {
            was: row.was,
            is: (row.was.and_then(|was| says.servers.get(was)), &row.is),
        });
        let made_of: Vec<_> = made_of.collect();
        let places = put_rows(run, TOOL_SERVERS, &made_of, |_, row, (was, server)| {
            say(row, *was, server)
        })?;
        let list = Gone::key(TOOL_SERVERS);
        gone.extend(places.into_iter().map(|at| list.clone().row(at)));
        if rows.is_empty() && run.item(TOOL_SERVERS).is_some_and(|list| list.is_array()) {
            gone.push(list);
        }
    }
    // The name that a server has in the file by the one it is to have.
    let was = |name: &ToolServerName| {
        let row = servers.and_then(|rows| rows.iter().find(|row| row.is.name == *name));
        let was = row.and_then(|row| says.servers.get(row.was?));
        was.map_or_else(|| name.to_string(), |server| server.name.to_string())
    };
    for change in agents {
        at_agent(run, change.agent, |table| {
            let environment = change.environment.unwrap_or_default();
            let names = change.servers.unwrap_or_default();
            if environment.is_empty() && names.is_empty() {
                return Some(());
            }
            let mut table = table.or_new(options_of(change.agent.role))?;
            if !environment.is_empty() {
                let had: Vec<_> = change.given.environment.names().collect();
                put_names(&mut table, ENVIRONMENT, &named(environment, &had))?;
            }
            if !names.is_empty() {
                let names: Vec<_> = names
                    .iter()
                    .map(|name| (was(name), name.as_str()))
                    .collect();
                put_list(&mut table, TOOL_SERVERS, &names)?;
            }
            Some(())
        })?;
    }
    Some(gone)
}

/// The variables of these `rows`, where the file `had` those.
fn named<'a>(
    rows: &'a [WantedRow<WantedVariable>],
    had: &[&'a AgentVariable],
) -> Vec<NamedText<'a>> {
    let rows = rows.iter().map(|row| NamedText {
        was: row.was.and_then(|was| Some(had.get(was)?.as_str())),
        name: row.is.name.as_str(),
        text: row.is.value.as_str(),
    });
    rows.collect()
}

/// Has the table of a tool server say this one, where it said the one that it `was`. What it says that this
/// one has not is gone from it, and what both have stays as it is written.
fn say(mut row: Place<'_>, was: Option<&ToolServer>, server: &ToolServer) -> Option<()> {
    let mut put = |key, says: &str| {
        if row.item(key).and_then(|item| item.as_str()) != Some(says) {
            row.set(key, says);
        }
    };
    put(NAME, server.name.as_str());
    match &server.is {
        ServerIs::Program(program) => {
            put(COMMAND, program.command());
            let had = match was.map(|was| &was.is) {
                Some(ServerIs::Program(was)) => Some(was.arguments()),
                Some(ServerIs::Address(_)) | None => None,
            };
            if had == Some(program.arguments()) {
                return Some(());
            }
            let arguments = program.arguments().iter();
            let arguments: Vec<_> = arguments
                .map(|argument| (argument.clone(), argument.as_str()))
                .collect();
            put_list(&mut row, ARGUMENTS, &arguments)
        }
        ServerIs::Address(address) => {
            put(URL, address.url());
            if address.headers().is_empty() {
                return Some(());
            }
            let headers = address.headers().iter().map(|header| NamedText {
                was: None,
                name: header.name(),
                text: header.variable().as_str(),
            });
            put_names(&mut row, HEADERS, &headers.collect::<Vec<_>>())
        }
    }
}

/// Has the list `key` of the `table` hold these texts, each with what it was. One that is there already
/// keeps what is written beside it.
fn put_list(table: &mut Place<'_>, key: &str, texts: &[(String, &str)]) -> Option<()> {
    let had = match table.item(key) {
        Some(list) => list.as_array()?.clone(),
        None if texts.is_empty() => return Some(()),
        None => Array::new(),
    };
    let mut taken = BTreeSet::new();
    let rows = texts.iter().map(|(was, is)| {
        let mut had = had.iter().map(Value::as_str).enumerate();
        let place = had.find(|(at, had)| *had == Some(was) && !taken.contains(at));
        let was = place.map(|(at, _)| at);
        taken.extend(was);
        let is = (*is).to_owned();
        WantedRow { was, is }
    });
    put_texts(table, key, &rows.collect::<Vec<_>>())
}

/// The tables of options that say nothing any more. One stays that alone says that its profile gives the
/// role an agent: without it, the role would have the usual one.
fn without_empty_options(run: &mut Place<'_>, agents: &[AgentChange<'_>]) -> Option<Vec<Gone>> {
    let mut gone = Vec::new();
    for change in agents {
        let agent = change.agent;
        at_agent(run, agent, |table| {
            let is_named = agent.profile.is_none() || table.item(agent.role.as_str()).is_some();
            let key = options_of(agent.role);
            if !is_named {
                table.or_new(key)?;
            } else if table.at(key).is_some_and(|options| options.is_empty()) {
                gone.push(options(agent));
            }
            Some(())
        })?;
    }
    Some(gone)
}
