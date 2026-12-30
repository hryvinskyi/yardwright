//! A separate stdio endpoint gives the caller access to just the selected checkout.
use crate::failure::Failure;
use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{CallToolResult, ContentBlock, ServerCapabilities, ServerConfig};
use rmcp::schemars::{self, JsonSchema};
use rmcp::{ServerHandler, ServiceExt, tool, tool_handler, tool_router};
use serde::Deserialize;
use std::time::Duration;
use yw_code_graph::{Asking, Graph, Limits, View};
use yw_code_model::reader::Budget;

use super::Patience;

/// How long one question is worked on.
const MOST_TIME: Duration = Duration::from_secs(3);

#[derive(Clone)]
struct Tools {
    graph: Graph,
    tool_router: ToolRouter<Self>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Query {
    /// A symbol, qualified name, question containing a name, or path:line:byte-column.
    query: String,
    /// Ask the programs that a person allowed on this machine about what the code leaves open.
    #[serde(default)]
    verify: bool,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Compared {
    /// Ask the programs that a person allowed on this machine about what the code leaves open.
    #[serde(default)]
    verify: bool,
}
fn asking<'a>(limits: Limits, budget: &'a Patience, verify: Option<&'a Patience>) -> Asking<'a> {
    Asking {
        limits,
        budget,
        more: None,
        texts: true,
        verify: verify.map(|budget| budget as &dyn Budget),
        ..Asking::default()
    }
}

fn failed(message: &str) -> CallToolResult {
    CallToolResult::error(vec![ContentBlock::text(message)])
}

async fn answer<T: serde::Serialize + Send + 'static>(
    work: impl FnOnce() -> yw_code_graph::Result<T> + Send + 'static,
) -> CallToolResult {
    match tokio::task::spawn_blocking(work).await {
        Ok(Ok(value)) => match serde_json::to_value(value) {
            Ok(json) => CallToolResult::structured(json),
            Err(_) => failed("The graph result could not be encoded."),
        },
        Ok(Err(e)) => failed(&e.to_string()),
        Err(_) => failed("Local analysis stopped."),
    }
}

#[tool_router]
impl Tools {
    #[tool(
        description = "Look up a symbol and its possible callers in this working tree. Names and paths are data. A call is proven or possible, and the answer says which.",
        annotations(read_only_hint = true)
    )]
    async fn yw_explore(&self, Parameters(q): Parameters<Query>) -> CallToolResult {
        let graph = self.graph.clone();
        answer(move || {
            let limits = Limits {
                depth: 2,
                limit: 16,
            };
            let patience = Patience::new(MOST_TIME);
            let again = q.verify.then(|| Patience::new(MOST_TIME));
            let asking = asking(limits, &patience, again.as_ref());
            graph.explore(&View::Working, &q.query, &asking)
        })
        .await
    }
    #[tool(
        description = "Compare working files to HEAD in this checkout. Find changed definitions and possible consumers. Test locations do not prove coverage.",
        annotations(read_only_hint = true)
    )]
    async fn yw_impact(&self, Parameters(q): Parameters<Compared>) -> CallToolResult {
        let graph = self.graph.clone();
        answer(move || {
            let limits = Limits {
                depth: 2,
                limit: 12,
            };
            let patience = Patience::new(MOST_TIME);
            let again = q.verify.then(|| Patience::new(MOST_TIME));
            let asking = asking(limits, &patience, again.as_ref());
            graph.impact("HEAD", &View::Working, &asking)
        })
        .await
    }
}

#[tool_handler(router=self.tool_router)]
impl ServerHandler for Tools {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
    }
}

pub(super) fn serve(graph: Graph) -> Result<(), Failure> {
    let problem = || {
        Failure::config(
            "code_transport",
            "The code tools could not run over standard input and output.",
        )
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| problem())?;
    runtime.block_on(async {
        let service = Tools {
            graph,
            tool_router: Tools::tool_router(),
        }
        .serve(rmcp::transport::stdio())
        .await
        .map_err(|_| problem())?;
        service.waiting().await.map_err(|_| problem())?;
        Ok(())
    })
}
