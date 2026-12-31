//! Documents of AsyncAPI: events by their channels, each sent or received.

use std::ops::Range;

use yw_code_model::gaps::GapReason;
use yw_code_model::interfaces::{Protocol, Side};
use yw_code_model::names::RelativePath;

use super::contents::{Description, Piece};
use super::report::{Found, Report, report};
use super::tree::NodeId;
use super::{InterfaceReader, InterfaceReport, is_called};

/// The two directions of a channel in a document of version 2. They are told from the other side:
/// what others publish to the channel the application receives.
const DIRECTIONS: [(&str, Side); 2] = [("publish", Side::Uses), ("subscribe", Side::Provides)];

/// Reads documents of AsyncAPI 2 and 3.
#[derive(Debug, Clone, Copy)]
pub(crate) struct AsyncApiReader;

/// What sends or receives events on one channel.
#[derive(Clone, Copy)]
struct Operation<'d> {
    name: Option<&'d str>,
    side: Side,
    node: NodeId,
    channel: NodeId,
    address: &'d str,
    at: &'d Range<usize>,
}

impl InterfaceReader for AsyncApiReader {
    fn reads(&self, file_name: &str) -> bool {
        is_called(file_name, "asyncapi")
    }

    fn version(&self) -> &'static str {
        "asyncapi-2"
    }

    fn operations(&self, path: &RelativePath, text: &[u8]) -> InterfaceReport {
        report(path, text, read)
    }
}

fn read(report: &mut Report<'_, '_>) {
    if !report.is_of("asyncapi", &["2.", "3."], "AsyncAPI 2 or 3") {
        return;
    }
    report.introduce();
    let tree = report.tree();
    let is_by_channel = tree
        .text_of(tree.root(), "asyncapi")
        .is_some_and(|version| version.starts_with("2."));
    if is_by_channel {
        by_channel(report);
    } else {
        by_operation(report);
    }
}

/// Reads a document whose channels hold their operations.
fn by_channel(report: &mut Report<'_, '_>) {
    let tree = report.tree();
    for (address, entry) in report.entries(tree.root(), "channels") {
        let Some((channel, _)) = report.followed(entry.value, &entry.at) else {
            continue;
        };
        report.look_for_a_merge(channel);
        for (direction, side) in DIRECTIONS {
            let Some(own) = tree.get(channel, direction) else {
                continue;
            };
            let operation = Operation {
                name: tree.text_of(own.value, "operationId"),
                side,
                node: own.value,
                channel,
                address,
                at: &own.at,
            };
            let message = tree.get(own.value, "message").map(|entry| entry.value);
            let several = message.and_then(|message| tree.get(message, "oneOf"));
            let several = several.and_then(|entry| tree.list(entry.value));
            let messages = several.map_or_else(|| message.into_iter().collect(), <[_]>::to_vec);
            events(
                report,
                operation,
                messages.into_iter().map(|one| (None, one)),
            );
        }
    }
}

/// Reads a document whose operations name their channels.
fn by_operation(report: &mut Report<'_, '_>) {
    let tree = report.tree();
    for (name, entry) in report.entries(tree.root(), "operations") {
        let Some((node, _)) = report.followed(entry.value, &entry.at) else {
            continue;
        };
        let side = match tree.text_of(node, "action") {
            Some("send") => Side::Provides,
            Some("receive") => Side::Uses,
            Some(_) | None => {
                let detail = format!("{name} says neither that it sends nor that it receives");
                report.lose(GapReason::GrammarError, Some(&entry.at), &detail);
                continue;
            }
        };
        let channel = tree.get(node, "channel");
        let channel = channel.and_then(|channel| report.followed(channel.value, &entry.at));
        let address = channel.and_then(|(channel, _)| tree.text_of(channel, "address"));
        let (Some((channel, _)), Some(address)) = (channel, address) else {
            let detail = format!("the address of the channel of {name} is not stated");
            report.lose(GapReason::UnresolvedName, Some(&entry.at), &detail);
            continue;
        };
        let operation = Operation {
            name: Some(name),
            side,
            node,
            channel,
            address,
            at: &entry.at,
        };
        let some = tree.get(node, "messages");
        let some = some.and_then(|entry| tree.list(entry.value));
        match some {
            Some(some) => events(report, operation, some.iter().map(|one| (None, *one))),
            // An operation that names none is of every message of its channel.
            None => {
                let all = report.entries(channel, "messages");
                let all = all.map(|(key, entry)| (Some(key), entry.value));
                events(report, operation, all);
            }
        }
    }
}

/// Whether a channel or an operation holds under a key what is not of all of its events.
fn is_apart(key: &str) -> bool {
    ["channel", "message", "messages", "publish", "subscribe"].contains(&key)
}

/// Adds each event of an operation, by the name that its message has: its own one, or the one under
/// which the document keeps it.
fn events<'d>(
    report: &mut Report<'d, '_>,
    operation: Operation<'d>,
    messages: impl Iterator<Item = (Option<&'d str>, NodeId)>,
) {
    let tree = report.tree();
    let security = tree.get(operation.node, "security");
    let mut is_empty = true;
    for (key, message) in messages {
        is_empty = false;
        let Some((node, kept_as)) = report.followed(message, operation.at) else {
            continue;
        };
        let own = tree.text_of(node, "name");
        if own.is_none() {
            // The name of the event may be among what is taken over.
            report.look_for_a_merge(node);
        }
        let Some(event) = own.or(kept_as).or(key) else {
            let detail = format!("an event on {} has no name", operation.address);
            report.lose(GapReason::UnresolvedName, Some(operation.at), &detail);
            continue;
        };
        report.add(&Found {
            side: operation.side,
            protocol: Protocol::Events,
            name: operation.name,
            operation: event.to_owned(),
            method: None,
            route: operation.address,
            at: operation.at,
            description: Description {
                pieces: &[
                    Piece::whole(node),
                    Piece {
                        node: operation.node,
                        is_apart,
                    },
                    Piece {
                        node: operation.channel,
                        is_apart,
                    },
                ],
                security: security.map(|entry| entry.value),
            },
        });
    }
    if is_empty {
        let detail = format!("no message is described on {}", operation.address);
        report.lose(GapReason::UnresolvedName, Some(operation.at), &detail);
    }
}
