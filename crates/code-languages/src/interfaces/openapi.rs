//! Documents of OpenAPI: operations of HTTP by their methods and routes.

use yw_code_model::interfaces::{Protocol, Side};
use yw_code_model::names::RelativePath;

use super::contents::{Description, Piece};
use super::report::{Found, Report, report};
use super::tree::NodeId;
use super::{InterfaceReader, InterfaceReport, is_called};

/// The keys under which a path has its operations.
const METHODS: [&str; 9] = [
    "get", "put", "post", "delete", "options", "head", "patch", "trace", "query",
];

/// The key of operations whose methods are written out.
const MORE_METHODS: &str = "additionalOperations";

/// Who may ask, for an operation or, beside the paths, for each that says nothing of it itself.
const SECURITY: &str = "security";

/// What stands beside the paths and holds for every operation.
const FOR_ALL: &str = "servers";

/// Reads documents of OpenAPI 3.
#[derive(Debug, Clone, Copy)]
pub(crate) struct OpenApiReader;

impl InterfaceReader for OpenApiReader {
    fn reads(&self, file_name: &str) -> bool {
        is_called(file_name, "openapi")
    }

    fn version(&self) -> &'static str {
        "openapi-2"
    }

    fn operations(&self, path: &RelativePath, text: &[u8]) -> InterfaceReport {
        report(path, text, read)
    }
}

fn read(report: &mut Report<'_, '_>) {
    if !report.is_of("openapi", &["3."], "OpenAPI 3") {
        return;
    }
    report.introduce();
    let root = report.tree().root();
    for (route, entry) in report.entries(root, "paths") {
        if route.starts_with("x-") {
            continue;
        }
        let mut items = vec![entry.value];
        // A path may hold operations of its own beside the reference to others.
        if let Some((item, _)) = report.followed(entry.value, &entry.at)
            && item != entry.value
        {
            items.push(item);
        }
        for item in items {
            operations(report, route, item);
        }
    }
}

/// Adds the operations of a path.
fn operations(report: &mut Report<'_, '_>, route: &str, item: NodeId) {
    let tree = report.tree();
    report.look_for_a_merge(item);
    let known = METHODS
        .iter()
        .filter_map(|key| tree.get(item, key).map(|entry| (*key, entry)));
    let known: Vec<_> = known.chain(report.entries(item, MORE_METHODS)).collect();
    let shared = Piece {
        node: item,
        is_apart: |key| METHODS.contains(&key) || key == MORE_METHODS,
    };
    let for_all = |key| tree.get(tree.root(), key).map(|entry| entry.value);
    for (key, entry) in known {
        let method = key.to_ascii_uppercase();
        let name = tree.text_of(entry.value, "operationId");
        let own = tree.get(entry.value, SECURITY).map(|entry| entry.value);
        let shared_security = for_all(SECURITY).filter(|_| own.is_none());
        let mut pieces = vec![Piece::whole(entry.value), shared];
        pieces.extend(shared_security.map(Piece::whole));
        pieces.extend(for_all(FOR_ALL).map(Piece::whole));
        report.add(&Found {
            side: Side::Unstated,
            protocol: Protocol::Http,
            name,
            operation: name.map_or_else(|| format!("{method} {route}"), str::to_owned),
            method: Some(method),
            route,
            at: &entry.at,
            description: Description {
                pieces: &pieces,
                security: own.or(shared_security),
            },
        });
    }
}
