//! Proof and action acknowledgements saved under the run's journal lock.

use std::collections::BTreeMap;
use std::fmt;
use std::fs::{self, File};
use std::io;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use yw_client::private_file::{self, Principal};
use yw_domain::tracker::{IssueLabel, LabelEventRef};
use yw_run_local::LabelFacts;

use crate::failure::Failure;

const FILE: &str = "issue-labels.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct Receipt {
    pub facts: LabelFacts,
    pub label: IssueLabel,
    pub event_ref: LabelEventRef,
    pub action: Option<u64>,
}

pub(super) struct Receipts {
    path: PathBuf,
    principal: Principal,
    entries: BTreeMap<String, Receipt>,
}

impl Receipts {
    pub fn read(path: PathBuf, principal: Principal) -> Result<Self, Failure> {
        let entries = match fs::read(path.join(FILE)) {
            Ok(body) => serde_json::from_slice(&body).map_err(failure)?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => BTreeMap::new(),
            Err(error) => return Err(failure(error)),
        };
        Ok(Self {
            path,
            principal,
            entries,
        })
    }

    pub fn get(&self, key: &str) -> Option<&Receipt> {
        self.entries.get(key)
    }

    pub fn save(&mut self, key: String, receipt: Receipt) -> Result<(), Failure> {
        self.entries.insert(key, receipt);
        let body = serde_json::to_string(&self.entries).map_err(failure)?;
        fs::create_dir_all(&self.path).map_err(failure)?;
        private_file::write(&self.path.join(FILE), &body, &self.principal).map_err(failure)?;
        File::open(&self.path)
            .and_then(|directory| directory.sync_all())
            .map_err(failure)
    }
}

pub(super) fn failure(error: impl fmt::Display) -> Failure {
    Failure::config(
        "run_label_journal",
        format!("Issue label reconciliation could not be recorded: {error}."),
    )
}
