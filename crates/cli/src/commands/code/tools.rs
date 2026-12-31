//! `yw code mcp`: a server of tools with the two questions to code and nothing else, for a caller who is
//! to have no part in the coordination of the project.

use std::sync::Arc;

use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{CallToolResult, Implementation, ServerCapabilities, ServerConfig};
use rmcp::service::RequestContext;
use rmcp::{RoleServer, ServerHandler, ServiceExt, tool, tool_handler, tool_router};
use tokio::sync::OnceCell;

use super::desk::HELD;
use crate::context::{Connection, Context};
use crate::failure::Failure;
use crate::hosts::{FollowedSession, HostSession};
use crate::mcp::code::{self, Code};
use crate::mcp::inputs::{ExploreInput, ImpactInput};

#[derive(Clone)]
struct Tools {
    ctx: Arc<Context>,
    code: Code,
    caller: Option<Arc<FollowedSession>>,
    /// Made by the first question to published code.
    connection: Arc<OnceCell<Arc<Connection>>>,
    tool_router: ToolRouter<Self>,
}

impl Tools {
    fn caller(&self) -> Option<String> {
        let caller = self.caller.as_ref()?;
        Some(HostSession::name(&caller.current()))
    }

    async fn connection(&self) -> Result<Arc<Connection>, Failure> {
        let made = self
            .connection
            .get_or_try_init(|| async { self.ctx.connect().await.map(Arc::new) });
        made.await.cloned()
    }
}

#[tool_router]
impl Tools {
    #[tool(description = code::EXPLORE, annotations(read_only_hint = true))]
    async fn yw_explore(
        &self,
        Parameters(input): Parameters<ExploreInput>,
        context: RequestContext<RoleServer>,
    ) -> CallToolResult {
        let given_up = code::given_up(&context);
        self.code
            .explore(input, self.caller(), given_up, self.connection())
            .await
    }

    #[tool(description = code::IMPACT, annotations(read_only_hint = true))]
    async fn yw_impact(
        &self,
        Parameters(input): Parameters<ImpactInput>,
        context: RequestContext<RoleServer>,
    ) -> CallToolResult {
        let given_up = code::given_up(&context);
        self.code
            .impact(input, self.caller(), given_up, self.connection())
            .await
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for Tools {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("yw", env!("CARGO_PKG_VERSION")))
    }
}

/// Serves the tools until the client leaves. A tree that another session holds now may be free or the
/// caller's by the next request, so that alone does not end them.
///
/// # Errors
/// A [`Failure`] when the graph or the settings of its programs cannot be read, or the client not be
/// spoken to.
pub(super) fn serve(ctx: Context, caller: Option<FollowedSession>) -> Result<(), Failure> {
    let ctx = Arc::new(ctx);
    let tools = Tools {
        code: Code::new(Arc::clone(&ctx)),
        ctx,
        caller: caller.map(Arc::new),
        connection: Arc::default(),
        tool_router: Tools::tool_router(),
    };
    if let Err(failure) = tools.code.open(tools.caller().as_deref())
        && failure.code != HELD
    {
        return Err(failure);
    }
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
        let service = tools.clone().serve(rmcp::transport::stdio()).await;
        let service = service.map_err(|_| problem())?;
        service.waiting().await.map_err(|_| problem())
    })?;
    tools.code.close(tools.caller().as_deref());
    Ok(())
}
