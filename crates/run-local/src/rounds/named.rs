//! The views that the work of a run named as what shows the change, and what an agent is given to look
//! at of them.

use std::path::Path;

use serde::{Deserialize, Serialize};

use yw_domain::commit::CommitSha;
use yw_domain::run::view::{After, ViewName};
use yw_run::{ItemBrief, NamedView, PicturesAtHand, ViewAtHand};

use super::{Progress, Rounds};
use crate::settings::ViewCommand;
use crate::views::{Side, ViewFiles};

/// Why an agent is given no picture that was taken: old ones are deleted.
const GONE: &str = "It is not on this machine any more.";

/// A view that the work named, in the words of its agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaptionedView {
    /// What it is called, a name that the settings of the run have.
    pub name: ViewName,
    /// What to look at, as the agent said it: it can be empty, have several lines or name folders of
    /// this machine.
    pub caption: String,
}

/// Those of `named` that `known` has, each once and with its first caption.
pub(super) fn known_views(named: Vec<NamedView>, known: &[ViewCommand]) -> Vec<CaptionedView> {
    let mut views: Vec<CaptionedView> = Vec::new();
    for NamedView { name, caption } in named {
        let Ok(name) = ViewName::parse(&name) else {
            continue;
        };
        if known.iter().any(|view| view.name == name) && views.iter().all(|view| view.name != name)
        {
            views.push(CaptionedView { name, caption });
        }
    }
    views
}

/// The folders outside the tree that an agent may read: that of the files of `item`, then that of
/// `pictures`.
pub(super) fn readable<'a>(
    item: &ItemBrief<'a>,
    pictures: Option<&'a PicturesAtHand>,
) -> Vec<&'a Path> {
    let files = item.files.map(|files| files.folder.as_path());
    let pictures = pictures.and_then(|pictures| pictures.folder.as_deref());
    files.into_iter().chain(pictures).collect()
}

impl Rounds<'_> {
    /// The names of the views that pictures are taken of.
    pub(super) fn view_names(&self) -> Vec<ViewName> {
        let views = self.settings.views.iter();
        views.map(|view| view.name.clone()).collect()
    }

    /// What an agent can look at of the views that the last work named, while the work is at `commit`;
    /// none when it named none that the settings still have. A picture that shows another commit, or
    /// whose file is gone, is not there for the agent, and without any it is given no folder.
    pub(super) fn pictures_at_hand(
        &self,
        progress: &Progress,
        commit: &CommitSha,
    ) -> Option<PicturesAtHand> {
        let files = ViewFiles::beside(self.records);
        let known = |name: &ViewName| self.settings.views.iter().any(|view| view.name == *name);
        let views: Vec<ViewAtHand> = progress
            .views
            .iter()
            .filter(|view| known(&view.name))
            .map(|CaptionedView { name, caption }| ViewAtHand {
                name: name.clone(),
                caption: caption.clone(),
                before: progress
                    .pictures
                    .before(name)
                    .and_then(|_| files.file(name, Side::Before)),
                after: match progress.pictures.after(name, commit) {
                    After::Picture(_) => {
                        files.file(name, Side::After).ok_or_else(|| GONE.to_owned())
                    }
                    After::Missing(why) => Err(why),
                },
            })
            .collect();
        if views.is_empty() {
            return None;
        }
        let is_seen = |view: &ViewAtHand| view.before.is_some() || view.after.is_ok();
        let folder = views.iter().any(is_seen).then(|| files.folder().ok());
        Some(PicturesAtHand {
            folder: folder.flatten(),
            views,
        })
    }
}

#[cfg(test)]
#[path = "named_tests.rs"]
mod tests;
