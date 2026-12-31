//! The graph of one checkout as the commands and the tools ask for it: opened where the hold of the tree
//! lets what is learned be kept, and let go of when that hold is over.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use yw_client::checkout::Checkout;
use yw_client::git_dirs::GitDirs;
use yw_client::paths::same_dir;
use yw_client::state::{StateDir, WorktreeHoldRecord, WorktreeState};
use yw_client::worktree_pool::read_marker;
use yw_code_graph::{Graph, Languages, worktree_key};
use yw_domain::ids::SessionId;
use yw_domain::worktree::WorktreeName;
use yw_secret::model::shown;

use super::adapters::{self, Groups};
use super::failure;
use crate::commands::kept_code::{Caches, Place, Tree};
use crate::commands::run::binding::Binding;
use crate::commands::worktree::pool::Pool;
use crate::context::{AGENT, host_name, label_on};
use crate::failure::Failure;
use crate::output::Printer;

/// The code of the refusal in a worktree that another session holds.
pub const HELD: &str = "worktree_held";

/// The graph of the checkout around one directory.
pub struct Desk {
    directory: PathBuf,
    state_base: PathBuf,
    env: HashMap<String, String>,
    caches: Caches,
    groups: Arc<Groups>,
    printer: Printer,
    open: Mutex<Option<Opened>>,
}

struct Opened {
    place: Place,
    graph: Graph,
}

/// Whose the tree is, as this machine knows it.
enum Whose {
    /// No pool lends it.
    Own,
    /// A pool lends it, and its records say to whom.
    Pooled {
        name: WorktreeName,
        state: Box<StateDir>,
        files: WorktreeState,
    },
    /// It was made for a pool, or may have been, and no record can be found.
    Unknown,
}

impl Whose {
    /// Whose the tree around `directory` is.
    fn of(directory: &Path, state_base: &Path) -> Self {
        // A pool lends linked worktrees only.
        let Some(dirs) = GitDirs::around(directory).filter(GitDirs::is_linked) else {
            return Self::Own;
        };
        let marker = read_marker(&dirs);
        let pool = match Checkout::discover(dirs.work_tree()) {
            Ok(Some(here)) => Pool::find(&here, state_base).map_err(|failure| failure.message),
            Ok(None) => Ok(None),
            Err(error) => Err(error.to_string()),
        };
        match (pool, marker) {
            (Ok(Some((pool, Some(name)))), _) => Self::lent(&pool, name),
            // The pool was made smaller, and who had the tree by then has it still.
            (Ok(Some((pool, None))), Some(marker))
                if same_dir(&pool.path(&marker.name), dirs.work_tree()) =>
            {
                Self::lent(&pool, marker.name)
            }
            (Ok(_), None) => Self::Own,
            (Ok(_), Some(_)) => Self::Unknown,
            (Err(reason), _) => {
                tracing::debug!(reason, "the pool of a worktree could not be read");
                Self::Unknown
            }
        }
    }

    fn lent(pool: &Pool, name: WorktreeName) -> Self {
        Self::Pooled {
            name,
            state: Box::new(pool.state().clone()),
            files: pool.files().clone(),
        }
    }
}

impl Desk {
    /// The desk of the checkout around `directory`, with the state directory of the client at
    /// `state_base`. The programs of its settings are started into `groups`, those of the process.
    ///
    /// # Errors
    /// A [`Failure`] outside a checkout.
    pub fn new(
        directory: PathBuf,
        state_base: PathBuf,
        env: &HashMap<String, String>,
        groups: Arc<Groups>,
        printer: Printer,
    ) -> Result<Self, Failure> {
        let key = worktree_key(&directory).map_err(failure)?;
        Ok(Self {
            caches: Caches::of(&state_base, &key),
            directory,
            state_base,
            env: env.clone(),
            groups,
            printer,
            open: Mutex::new(None),
        })
    }

    /// The graph for a question of the session `caller`, by its name after the machine's in its label, or
    /// of the command line without one. Who holds the tree is looked at each time. The graph stays open
    /// while its place does; when another hold stands, or none, it is let go of with the programs it
    /// started.
    ///
    /// # Errors
    /// A refusal while another session holds the tree, and a [`Failure`] when the graph or the settings
    /// of its programs cannot be read.
    pub fn graph(&self, caller: Option<&str>) -> Result<Graph, Failure> {
        let mut open = self.opened();
        let whose = Whose::of(&self.directory, &self.state_base);
        let place = self.place(&whose, caller);
        if let Some(opened) = open.as_ref().filter(|opened| opened.place == place) {
            return Ok(opened.graph.clone());
        }
        if open.take().is_some() {
            // A system that deletes no open file kept it until now.
            self.clear();
        }
        if let (Place::Refused(record), Whose::Pooled { name, .. }) = (&place, &whose) {
            return Err(held(name, record));
        }
        if place == Place::Memory {
            self.printer.note(
                "Nothing is kept of what is learned here: by the records of this machine nobody holds this worktree of a pool, or it is not ready yet.",
            );
        }
        let cache = self.caches.at(&place);
        let (cache, languages) = (cache.as_deref(), Languages::standard());
        let graph = match adapters::host(&self.directory, &self.env, &self.groups)? {
            Some(host) => Graph::open_with(&self.directory, cache, languages, host),
            None => Graph::open(&self.directory, cache, languages),
        };
        let graph = graph.map_err(failure)?;
        let opened = open.insert(Opened { place, graph });
        Ok(opened.graph.clone())
    }

    /// Lets go of the graph. A hold that ended while it was open had its directory deleted before the
    /// last was written into it, so it is deleted again.
    pub fn close(&self, caller: Option<&str>) {
        let Some(Opened { place, graph }) = self.opened().take() else {
            return;
        };
        drop(graph);
        let is_of_hold = matches!(place, Place::Hold(_));
        if is_of_hold && place != self.place(&Whose::of(&self.directory, &self.state_base), caller)
        {
            self.clear();
        }
    }

    /// Deletes what is kept of this tree but for the place that stands.
    pub fn clear(&self) {
        let cleared = match Whose::of(&self.directory, &self.state_base) {
            Whose::Own => self.caches.clear(|| Place::Own.directory()),
            Whose::Pooled { name, files, .. } => self.caches.clear(|| {
                let record = files.hold(&name)?;
                Place::kept_for(&record).directory()
            }),
            // The hold that stands cannot be named, so nothing is deleted.
            Whose::Unknown => Ok(()),
        };
        if let Err(undeleted) = cleared {
            self.printer.warn(&undeleted.to_string());
        }
    }

    fn opened(&self) -> MutexGuard<'_, Option<Opened>> {
        self.open.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn place(&self, whose: &Whose, caller: Option<&str>) -> Place {
        match whose {
            Whose::Own => Place::of(Tree::Own, None),
            Whose::Unknown => Place::of(Tree::Pooled(None), None),
            Whose::Pooled { name, state, files } => {
                let record = files.hold(name);
                let session = record.as_ref().and_then(|_| self.session(state, caller));
                Place::of(Tree::Pooled(record.as_ref()), session)
            }
        }
    }

    /// The session that a take of `caller` is for: in a run, that of the run. None when this machine knows
    /// of none.
    fn session(&self, state: &StateDir, caller: Option<&str>) -> Option<SessionId> {
        if Binding::requested(&self.env) {
            let binding = Binding::find(&self.env, &self.directory).ok()?;
            return binding?.session.map(|run| run.id);
        }
        state.session(&label_on(&host_name().ok()?, caller.unwrap_or(AGENT))?)
    }
}

/// The refusal in the worktree `name`, which the session of `record` holds.
fn held(name: &WorktreeName, record: &WorktreeHoldRecord) -> Failure {
    let agent = record.agent.as_ref();
    let holder = agent.map_or_else(
        || "another session".to_owned(),
        |agent| format!("the agent {agent} of another session"),
    );
    let purpose = record.purpose.as_ref();
    let purpose = purpose.map_or_else(String::new, |purpose| {
        format!(" for {}", shown(purpose.as_str()))
    });
    Failure::refused(
        HELD,
        format!(
            "{name} is held by {holder}{purpose}. What is not committed there is only for that session. Take a worktree of your own with yw worktree take."
        ),
    )
}
