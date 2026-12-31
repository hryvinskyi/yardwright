//! The first record of a run: what is known of it before anything is done.

use std::collections::BTreeSet;
use std::path::PathBuf;

use yw_client::api::ItemFile;
use yw_domain::run::agents::ProfileName;
use yw_domain::run::start_point::NewBranchName;
use yw_run::Run;
use yw_run_local::Progress;

use super::super::super::journal::record::{
    AgreedCode, Beginning, LinkedClaim, Policy, Record, SeenApart,
};
use super::super::destination::Goes;

pub(in crate::commands::run::work) struct InitialRun {
    pub(in crate::commands::run::work) title: String,
    pub(in crate::commands::run::work) text: String,
    pub(in crate::commands::run::work) files: Vec<ItemFile>,
    pub(in crate::commands::run::work) checkout: PathBuf,
    pub(in crate::commands::run::work) areas: Vec<String>,
    pub(in crate::commands::run::work) run: Run,
    pub(in crate::commands::run::work) policy: Policy,
    pub(in crate::commands::run::work) related: Vec<LinkedClaim>,
    pub(in crate::commands::run::work) goes: Goes,
    pub(in crate::commands::run::work) beginning: Option<Beginning>,
    pub(in crate::commands::run::work) agreed_fork_code: Option<AgreedCode>,
    pub(in crate::commands::run::work) branch: Option<NewBranchName>,
    pub(in crate::commands::run::work) profile: Option<ProfileName>,
}

impl InitialRun {
    pub(in crate::commands::run::work) fn persist(
        self,
        write: impl FnOnce(&Record) -> std::io::Result<()>,
    ) -> std::io::Result<Record> {
        let (destination, base_here) = match self.goes {
            Goes::To(to) => (Some(to), None),
            Goes::Nowhere { base, .. } => (None, Some(base)),
        };
        let record = Record {
            title: self.title,
            text: self.text,
            files: self.files,
            checkout: self.checkout,
            areas: self.areas,
            beginning: self.beginning,
            agreed_fork_code: self.agreed_fork_code,
            branch: self.branch,
            profile: self.profile,
            progress: Progress::of(self.run),
            preparing_tree: None,
            named_at: None,
            lease: None,
            policy: Some(self.policy),
            keeps_its_own: true,
            knows_copy_and_clean_up: true,
            knows_environment_and_tool_servers: true,
            told: false,
            hold: None,
            noted_answer: None,
            answered_hold: None,
            remote_answer: None,
            related: self.related,
            primary: None,
            taken_on: None,
            claim_session: None,
            claim_in_flight: false,
            primary_ownership: None,
            destination,
            base_here,
            publication: None,
            standing: None,
            shown: None,
            look: None,
            kept: None,
            left: None,
            new_base: None,
            apart: SeenApart::default(),
            text_of: Vec::new(),
            ci: None,
            acknowledged: BTreeSet::new(),
            settled: BTreeSet::new(),
            opened_pull: false,
            labeled: false,
            pending: None,
            status_read_failure: None,
            stages: Vec::new(),
            safe_diagnostics: true,
            cleanup_pending: false,
            branch_deletion: None,
        };
        write(&record)?;
        Ok(record)
    }
}

#[cfg(test)]
pub(in crate::commands::run::work) mod initial_journal {
    use super::super::super::super::journal::record::Destination;
    use super::super::super::super::sample::asked_for_in_a_pull;
    use super::*;
    use yw_run::RunKey;
    use yw_run_local::RunFile;

    /// A run as it starts, with nothing done yet.
    pub(in crate::commands::run::work) fn initial() -> InitialRun {
        let key = RunKey::parse("r-0123456789ab").unwrap();
        let file = RunFile::parse(
            "[run]\nbase='origin/release'\n[[run.checks]]\nname='build'\ncommand='true'",
        );
        let settings = file.unwrap().settings;
        InitialRun {
            title: "Adjust totals".into(),
            text: String::new(),
            files: Vec::new(),
            checkout: PathBuf::from("widgets"),
            areas: Vec::new(),
            run: Run::new(key, yw_domain::ids::ItemId(1), settings.limits),
            policy: Policy {
                settings,
                base_chosen: false,
                implementer: "worker".into(),
                reviewer: "reviewer".into(),
                isolations: Default::default(),
                extensions: Vec::new(),
            },
            related: Vec::new(),
            goes: Goes::To(Destination::new("acme/api", "release")),
            beginning: None,
            agreed_fork_code: None,
            branch: None,
            profile: None,
        }
    }

    #[test]
    fn the_first_write_includes_all_that_was_asked_even_if_startup_ends_there() {
        let mut first = Vec::new();
        let asked = InitialRun {
            beginning: Some(asked_for_in_a_pull()),
            branch: Some("alice/rates".parse().unwrap()),
            profile: Some("quick".parse().unwrap()),
            ..initial()
        };
        let result = asked.persist(|record| {
            first = serde_json::to_vec(record).unwrap();
            Err(std::io::ErrorKind::Interrupted.into())
        });
        assert_eq!(result.unwrap_err().kind(), std::io::ErrorKind::Interrupted);
        let saved: Record = serde_json::from_slice(&first).unwrap();
        assert_eq!(
            saved.destination,
            Some(Destination::new("acme/api", "release"))
        );
        assert_eq!(saved.beginning, Some(asked_for_in_a_pull()));
        assert_eq!(saved.branch, Some("alice/rates".parse().unwrap()));
        assert_eq!(saved.profile, Some("quick".parse().unwrap()));
        assert!(saved.stages.is_empty());
        assert!(saved.primary.is_none());
    }
}
