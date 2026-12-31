//! What only the file can say of a change: whether there is what it is made of, and whether each agent is
//! given what there is and what its program takes.

use std::collections::BTreeMap;

use yw_domain::run::commands::WantedRow;
use yw_domain::run::tools::{
    RowRefused, StandingAgent, ToolServer, ToolServerName, ToolsFault, ToolsField,
    ToolsFieldRefused, ToolsPart, WantedAgentTools, WantedTools, WantedVariable,
};

use super::{Given, ToolsFile};

/// The tool servers that there will be, each with the name that it has in the file; `None` for a new one.
type There<'a> = BTreeMap<&'a ToolServerName, Option<&'a ToolServerName>>;

impl ToolsFile {
    /// Whether what is `wanted` can be made of what the file says.
    pub(super) fn can_be(&self, wanted: &WantedTools) -> Result<(), ToolsFieldRefused> {
        const PART: ToolsPart = ToolsPart::Agents;
        let there = self.there(wanted.servers())?;
        for (row, agent) in wanted.agents().iter().enumerate() {
            let shown = self.standing.agents.iter();
            let shown = shown.clone().find(|shown| shown.agent == agent.agent);
            let given = self.says.agents.get(&agent.agent);
            let Some((shown, given)) = shown.zip(given) else {
                let whole = ToolsFieldRefused::whole(PART, Some(row), ToolsFault::NoAgent);
                return Err(whole);
            };
            if let Some(rows) = &agent.environment {
                has_variables(shown, given, rows).map_err(|why| why.of(PART, row))?;
            }
            has_servers(shown, given, agent, &there).map_err(|why| why.of(PART, row))?;
        }
        let mut left = self.says.agents.iter().filter(|(agent, _)| {
            let mut asked = wanted.agents().iter();
            !asked.any(|asked| asked.agent == **agent)
        });
        if left.any(|(_, given)| !keeps_servers(given, &there)) {
            let whole = ToolsFieldRefused::whole(ToolsPart::Servers, None, ToolsFault::NoServer);
            return Err(whole);
        }
        Ok(())
    }

    fn there<'a>(
        &'a self,
        wanted: Option<&'a [WantedRow<ToolServer>]>,
    ) -> Result<There<'a>, ToolsFieldRefused> {
        const PART: ToolsPart = ToolsPart::Servers;
        let had = &self.says.servers;
        let Some(rows) = wanted else {
            let stay = had.iter().map(|server| (&server.name, Some(&server.name)));
            return Ok(stay.collect());
        };
        if self.standing.servers.is_in_file() {
            return Err(ToolsFieldRefused::whole(PART, None, ToolsFault::InFile));
        }
        let there = rows.iter().enumerate().map(|(row, server)| {
            let was = server.was.map(|was| {
                let was = had.get(was).map(|server| &server.name);
                was.ok_or_else(|| ToolsField::Was.refused(ToolsFault::Was).of(PART, row))
            });
            Ok((&server.is.name, was.transpose()?))
        });
        there.collect()
    }
}

/// Whether the agent that is `shown` can have the variables of these `rows` in the place of those it is
/// `given`.
fn has_variables(
    shown: &StandingAgent,
    given: &Given,
    rows: &[WantedRow<WantedVariable>],
) -> Result<(), RowRefused> {
    if shown.environment.is_in_file() {
        return Err(ToolsField::Variable.refused(ToolsFault::InFile));
    }
    let there = given.environment.names().count();
    for (at, row) in rows.iter().enumerate() {
        if row.was.is_some_and(|was| was >= there) {
            return Err(ToolsField::Was.refused_at(at, ToolsFault::Was));
        }
        let stays = given.environment.value(&row.is.name) == Some(&row.is.value);
        if shown.takes_no_variables.is_some() && !stays {
            return Err(ToolsField::Variable.refused_at(at, ToolsFault::NotTaken));
        }
    }
    Ok(())
}

/// Whether the agent that is `shown` can have the tool servers that are `wanted`, or those it is `given`
/// where these stay, once only those are `there`.
fn has_servers(
    shown: &StandingAgent,
    given: &Given,
    wanted: &WantedAgentTools,
    there: &There<'_>,
) -> Result<(), RowRefused> {
    let Some(names) = &wanted.servers else {
        return if keeps_servers(given, there) {
            Ok(())
        } else {
            Err(ToolsField::Server.refused(ToolsFault::NoServer))
        };
    };
    for (at, name) in names.iter().enumerate() {
        let Some(was) = there.get(name) else {
            return Err(ToolsField::Server.refused_at(at, ToolsFault::NoServer));
        };
        let stays = was.is_some_and(|was| given.servers.contains(was));
        if shown.takes_no_servers.is_some() && !stays {
            return Err(ToolsField::Server.refused_at(at, ToolsFault::NotTaken));
        }
    }
    Ok(())
}

/// Whether every tool server that an agent is `given` is `there` under its name. Another one that takes
/// the name is not what the person gave the agent.
fn keeps_servers(given: &Given, there: &There<'_>) -> bool {
    let mut names = given.servers.iter();
    names.all(|name| there.get(name) == Some(&Some(name)))
}
