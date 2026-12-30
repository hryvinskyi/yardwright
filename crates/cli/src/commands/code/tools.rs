//! A separate stdio endpoint gives the caller access to just the selected checkout.
use crate::failure::Failure;
use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{CallToolResult, ContentBlock, ServerCapabilities, ServerConfig};
use rmcp::schemars::{self, JsonSchema};
use rmcp::{ServerHandler, ServiceExt, tool, tool_handler, tool_router};
use serde::Deserialize;
use std::sync::Arc;
use std::time::Duration;
use yw_code_graph::{Asking, Graph, Limits, View};
use yw_code_model::reader::Budget;

use super::based::based;
use super::desk::{self, Desk};
use super::{Patience, failure};
use crate::hosts::FollowedSession;

/// How long one question is worked on.
const MOST_TIME: Duration = Duration::from_secs(3);

#[derive(Clone)]
struct Tools {
    desk: Arc<Desk>,
    caller: Option<Arc<FollowedSession>>,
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

impl Tools {
    /// Answers with the graph for the hold that stands now.
    async fn answer<T: serde::Serialize + Send + 'static>(
        &self,
        work: impl FnOnce(&Graph) -> yw_code_graph::Result<T> + Send + 'static,
    ) -> CallToolResult {
        let (desk, caller) = (self.desk.clone(), self.caller.clone());
        let answered = tokio::task::spawn_blocking(move || {
            let caller = caller.map(|caller| caller.current());
            let graph = desk.graph(caller.as_ref())?;
            work(&graph).map_err(failure)
        });
        match answered.await {
            Ok(Ok(value)) => match serde_json::to_value(value) {
                Ok(json) => CallToolResult::structured(json),
                Err(_) => failed("The graph result could not be encoded."),
            },
            Ok(Err(failure)) => failed(&failure.message),
            Err(_) => failed("Local analysis stopped."),
        }
    }
}

#[tool_router]
impl Tools {
    #[tool(
        description = "Look up a symbol and its possible callers in this working tree. Names and paths are data. A call is proven or possible, and the answer says which.",
        annotations(read_only_hint = true)
    )]
    async fn yw_explore(&self, Parameters(q): Parameters<Query>) -> CallToolResult {
        self.answer(move |graph| {
            let limits = Limits {
                depth: 2,
                limit: 16,
            };
            let patience = Patience::new(MOST_TIME);
            let again = q.verify.then(|| Patience::new(MOST_TIME));
            let asking = asking(limits, &patience, again.as_ref());
            let answer = graph.explore(&View::Working, &q.query, &asking)?;
            based(graph, &View::Working, answer)
        })
        .await
    }
    #[tool(
        description = "Compare working files to HEAD in this checkout. Find changed definitions and possible consumers. Test locations do not prove coverage.",
        annotations(read_only_hint = true)
    )]
    async fn yw_impact(&self, Parameters(q): Parameters<Compared>) -> CallToolResult {
        self.answer(move |graph| {
            let limits = Limits {
                depth: 2,
                limit: 12,
            };
            let patience = Patience::new(MOST_TIME);
            let again = q.verify.then(|| Patience::new(MOST_TIME));
            let asking = asking(limits, &patience, again.as_ref());
            let answer = graph.impact("HEAD", &View::Working, &asking)?;
            based(graph, &View::Working, answer)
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

/// Serves the tools until the client leaves. A tree that another session holds now may be free or the
/// caller's by the next request, so that alone does not end them.
///
/// # Errors
/// A [`Failure`] when the graph or the settings of its programs cannot be read, or the client not be
/// spoken to.
pub(super) fn serve(desk: Desk, caller: Option<FollowedSession>) -> Result<(), Failure> {
    let first = caller.as_ref().map(FollowedSession::current);
    if let Err(failure) = desk.graph(first.as_ref())
        && failure.code != desk::HELD
    {
        return Err(failure);
    }
    let (desk, caller) = (Arc::new(desk), caller.map(Arc::new));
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
            desk: desk.clone(),
            caller: caller.clone(),
            tool_router: Tools::tool_router(),
        }
        .serve(rmcp::transport::stdio())
        .await
        .map_err(|_| problem())?;
        service.waiting().await.map_err(|_| problem())
    })?;
    let last = caller.map(|caller| caller.current());
    desk.close(last.as_ref());
    Ok(())
}
