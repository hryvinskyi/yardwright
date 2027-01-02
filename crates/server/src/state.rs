//! What every handler can reach, and the options it is built from.

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use yw_app::ports::{Clock, TokenGenerator};
use yw_app::use_cases::{NewProjects, UseCases};
use yw_domain::forge::ForgeRegistry;
use yw_domain::ref_scheme::RefSchemeRegistry;
use yw_search::SearchItems;

use crate::adapters::{OsTokens, SystemClock};
use crate::client_ip::ClientIpPolicy;
use crate::code_graphs::CodeGraphs;
use crate::file_traffic::{FileTraffic, FileTrafficOptions};
use crate::knowledge::KnowledgeSearch;
use crate::live::LiveDocuments;
use crate::rate_limit::{AuthLimiter, LimitPolicy};
use crate::stream::EventStreams;
use crate::versions::ClientVersions;

/// How long a request may take when nothing else is configured.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

/// How the router treats the network around it, and the clock and secrets its pages use.
#[derive(Clone)]
pub struct HttpOptions {
    /// How the client's address is told.
    pub client_ip: ClientIpPolicy,
    /// The limit on failed sign-ins.
    pub limits: LimitPolicy,
    /// The limit on links to sign in asked for by mail.
    pub link_limits: LimitPolicy,
    /// How long a request may take.
    pub timeout: Duration,
    /// How many files may be on their way at once, and for how long each.
    pub files: FileTrafficOptions,
    /// The time the pages show and count from.
    pub clock: Arc<dyn Clock>,
    /// Where the secrets of the sign-in form come from.
    pub tokens: Arc<dyn TokenGenerator>,
    /// The oldest client served and the client recommended.
    pub versions: ClientVersions,
    /// Who makes projects on this server.
    pub new_projects: NewProjects,
    /// Where the operator takes reports of problems with yw, when they take them themselves.
    pub support_url: Option<String>,
    /// Whether projects may turn on a knowledge base.
    pub trial_knowledge: bool,
    /// The reference schemes the pages name tickets and trackers' pages by: the same registry the
    /// use cases hold, so a page and an answer of the API read a reference alike.
    pub ref_schemes: Arc<RefSchemeRegistry>,
    /// The forges whose pages the pages link a repository's issues, branches, files and commits
    /// to.
    pub forges: Arc<ForgeRegistry>,
    /// The graphs of code that the team shares.
    pub code: CodeGraphs,
    /// The search of notes.
    pub knowledge: KnowledgeSearch,
    /// The documents that people have open; without it nobody opens any.
    pub live: Option<LiveDocuments>,
}

impl Default for HttpOptions {
    fn default() -> Self {
        Self {
            client_ip: ClientIpPolicy::new(None),
            limits: LimitPolicy::default(),
            link_limits: LimitPolicy::for_links(),
            timeout: REQUEST_TIMEOUT,
            files: FileTrafficOptions::default(),
            clock: Arc::new(SystemClock),
            tokens: Arc::new(OsTokens),
            versions: ClientVersions::default(),
            new_projects: NewProjects::Operator,
            support_url: None,
            trial_knowledge: false,
            ref_schemes: Arc::new(RefSchemeRegistry::standard()),
            forges: Arc::new(ForgeRegistry::standard()),
            code: CodeGraphs::default(),
            knowledge: KnowledgeSearch::default(),
            live: None,
        }
    }
}

impl fmt::Debug for HttpOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HttpOptions")
            .field("client_ip", &self.client_ip)
            .field("limits", &self.limits)
            .field("link_limits", &self.link_limits)
            .field("timeout", &self.timeout)
            .field("files", &self.files)
            .field("versions", &self.versions)
            .field("new_projects", &self.new_projects)
            .field("support_url", &self.support_url)
            .field("trial_knowledge", &self.trial_knowledge)
            .finish_non_exhaustive()
    }
}

/// What every handler can reach.
#[derive(Clone)]
pub struct AppState {
    /// The use cases.
    pub(crate) app: Arc<UseCases>,
    /// The search of a project's items.
    pub(crate) search: Arc<SearchItems>,
    /// The failed sign-ins per address.
    pub(crate) limiter: Arc<AuthLimiter>,
    /// The links to sign in asked for per address.
    pub(crate) link_limiter: Arc<AuthLimiter>,
    /// How the client's address is told.
    pub(crate) client_ip: Arc<ClientIpPolicy>,
    /// The event streams.
    pub(crate) streams: EventStreams,
    /// The time the pages show and count from.
    pub(crate) clock: Arc<dyn Clock>,
    /// Where the secrets of the sign-in form come from.
    pub(crate) tokens: Arc<dyn TokenGenerator>,
    /// The oldest client served and the client recommended.
    pub(crate) versions: Arc<ClientVersions>,
    /// Who makes projects on this server.
    pub(crate) new_projects: NewProjects,
    /// Where the operator takes reports of problems with yw, when they take them themselves.
    pub(crate) support_url: Option<Arc<str>>,
    /// Whether projects may turn on a knowledge base.
    pub(crate) trial_knowledge: bool,
    /// The reference schemes the pages read references by.
    pub(crate) ref_schemes: Arc<RefSchemeRegistry>,
    /// The forges the pages link a repository's pages to.
    pub(crate) forges: Arc<ForgeRegistry>,
    /// The files on their way in and out.
    pub(crate) files: Arc<FileTraffic>,
    /// The graphs of code that the team shares.
    pub(crate) code: CodeGraphs,
    /// The search of notes.
    pub(crate) knowledge: KnowledgeSearch,
    /// The documents that people have open.
    pub(crate) live: Option<LiveDocuments>,
}

impl AppState {
    /// The state over these use cases and this search, built as `options` say.
    pub(crate) fn new(
        app: Arc<UseCases>,
        search: Arc<SearchItems>,
        streams: EventStreams,
        options: HttpOptions,
    ) -> Self {
        Self {
            app,
            search,
            limiter: Arc::new(AuthLimiter::new(options.limits)),
            link_limiter: Arc::new(AuthLimiter::new(options.link_limits)),
            client_ip: Arc::new(options.client_ip),
            streams,
            clock: options.clock,
            tokens: options.tokens,
            versions: Arc::new(options.versions),
            new_projects: options.new_projects,
            support_url: options.support_url.map(Arc::from),
            trial_knowledge: options.trial_knowledge,
            ref_schemes: options.ref_schemes,
            forges: options.forges,
            files: Arc::new(FileTraffic::new(options.files)),
            code: options.code,
            knowledge: options.knowledge,
            live: options.live,
        }
    }
}
