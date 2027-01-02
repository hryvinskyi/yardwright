//! Tells the rooms where their documents stand.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use tokio::sync::broadcast;
use tokio::sync::broadcast::error::RecvError;

use yw_domain::ids::{DocumentId, ProjectId};

use super::Shared;
use super::room::Inside;
use crate::adapters::Wakeup;

pub(super) async fn watch(shared: &Arc<Shared>, mut wakeups: broadcast::Receiver<Wakeup>) {
    let mut stop = shared.stop.clone();
    let mut now_and_then = tokio::time::interval(shared.options.look_again);
    now_and_then.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut is_listening = true;
    loop {
        let project = tokio::select! {
            () = stop.stopped() => return,
            _ = now_and_then.tick() => None,
            woken = wakeups.recv(), if is_listening => match woken {
                Ok(wakeup) => Some(wakeup.project),
                Err(RecvError::Lagged(_)) => None,
                Err(RecvError::Closed) => {
                    is_listening = false;
                    continue;
                }
            },
        };
        tokio::select! {
            () = stop.stopped() => return,
            () = look(shared, project) => {}
        }
    }
}

/// Looks where the open documents of a project, or of all of them, stand.
async fn look(shared: &Arc<Shared>, project: Option<ProjectId>) {
    let mut open: BTreeMap<ProjectId, BTreeSet<DocumentId>> = BTreeMap::new();
    for (of, document) in shared.rooms().keys() {
        if project.is_none_or(|project| project == *of) {
            open.entry(*of).or_default().insert(*document);
        }
    }
    for (project, documents) in open {
        let looks = match shared.app.write_live.look(project, &documents).await {
            Ok(looks) => looks,
            Err(error) => {
                tracing::error!(%project, code = error.code(), error = ?error, "where the open documents stand could not be read");
                continue;
            }
        };
        for (document, look) in looks {
            let room = shared.rooms().get(&(project, document)).cloned();
            if let Some(room) = room {
                // A room that is gone needs to know nothing.
                drop(room.send(Inside::Look(look.ok())).await);
            }
        }
    }
}
