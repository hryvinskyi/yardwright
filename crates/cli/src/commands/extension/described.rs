//! What `yw extension check` tells of an extension.

use serde::Serialize;
use yw_domain::run::story::plain_line;
use yw_extension::SettingsSchema;
use yw_extension_host::{Installed, MadeOf};

/// An extension as it says itself what it is.
#[derive(Serialize)]
pub(super) struct Described<'a> {
    id: &'a str,
    version: &'a str,
    made_as: MadeAs,
    /// The version of the calls by which yw speaks to it.
    protocol: u32,
    operations: Vec<&'a str>,
    settings: &'a SettingsSchema,
    variables: Vec<&'a str>,
    /// The memory it may have, in MiB, when yw holds it to one.
    #[serde(skip_serializing_if = "Option::is_none")]
    memory_mib: Option<u32>,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum MadeAs {
    Program,
    Module,
    BuiltIn,
}

impl<'a> Described<'a> {
    pub(super) fn of(installed: &'a Installed) -> Self {
        Self {
            id: installed.id().as_str(),
            version: installed.version().as_str(),
            made_as: match installed.pin().made_of {
                MadeOf::Program { .. } => MadeAs::Program,
                MadeOf::Module { .. } => MadeAs::Module,
                MadeOf::BuiltIn => MadeAs::BuiltIn,
            },
            protocol: installed.protocol().number(),
            operations: installed.operations().iter().map(String::as_str).collect(),
            settings: installed.settings(),
            variables: installed.variables().iter().map(String::as_str).collect(),
            memory_mib: installed.memory_mib(),
        }
    }

    pub(super) fn text(&self) -> String {
        let held = match (self.made_as, self.memory_mib) {
            (MadeAs::Program, _) => {
                "It is a program, and can do on this machine whatever you can. yw ends it when its time is \
                 up, with all that it started."
                    .to_owned()
            }
            (MadeAs::Module, memory) => format!(
                "It is a WebAssembly module. It reads the tree with the work and the list of its files, and \
                 reaches nothing else.{}",
                memory.map_or_else(String::new, |mib| format!(" It may use {mib} MiB of memory."))
            ),
            (MadeAs::BuiltIn, _) => "It is built into this yw.".to_owned(),
        };
        let mut lines = vec![
            format!("{} {} can be plugged in.", self.id, self.version),
            held,
            format!("Operations: {}", shown(&self.operations)),
            format!("Protocol: {}", self.protocol),
        ];
        let settings = self.settings.rules().map(|(name, rule)| {
            let need = if rule.required { ", needed" } else { "" };
            format!("  {}: {}{need}", plain_line(name), rule.r#type)
        });
        let settings: Vec<String> = settings.collect();
        if settings.is_empty() {
            lines.push("Settings: none".to_owned());
        } else {
            lines.push("Settings:".to_owned());
            lines.extend(settings);
        }
        lines.push(format!("Variables: {}", shown(&self.variables)));
        lines.join("\n")
    }
}

fn shown(names: &[&str]) -> String {
    if names.is_empty() {
        return "none".to_owned();
    }
    let names: Vec<String> = names.iter().copied().map(plain_line).collect();
    names.join(", ")
}
