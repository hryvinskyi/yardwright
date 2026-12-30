//! What members ask of the runs on this machine beside orders: their outputs, their trees, the names of
//! their files, what conflicts with their base, and that the work they left is deleted.

use std::io;

use yw_client::api::GivenRunAsk;
use yw_domain::run::ask::{MachineAnswer, RunWant};
use yw_domain::run::output::{RunOutputs, WantedOutput};
use yw_run::RunKey;
use yw_run_local::Outputs;

use super::super::decide::Here;
use super::super::openers::{TreeAim, TreeNews};
use super::Desk;

impl Desk {
    /// What is asked of a run that is written down here. What takes longer is begun, and the answer is how
    /// it stands then; asked again meanwhile, it is not begun a second time. An output that cannot be
    /// read is told as one that is not there.
    ///
    /// # Errors
    /// The list of the run's outputs cannot be read.
    pub async fn answer(
        &mut self,
        ask: &GivenRunAsk,
        here: &Here,
    ) -> io::Result<(MachineAnswer, Option<TreeNews>)> {
        let run = &ask.run;
        let news = match &ask.want {
            RunWant::Outputs { part } => return Ok((self.outputs(run, *part, here)?, None)),
            RunWant::Trees => None,
            RunWant::OpenTree => self.openers.begin(run, TreeAim::Open, &self.runs),
            RunWant::CloseTree => self.openers.begin(run, TreeAim::Close, &self.runs),
            RunWant::Files { sought } => {
                let files = self.files_of(run, sought.clone()).await;
                return Ok((MachineAnswer::Files { files }, None));
            }
            RunWant::Conflicts => {
                let conflicts = self.conflicts_of(run);
                return Ok((MachineAnswer::Conflicts { conflicts }, None));
            }
            RunWant::DeleteWork { loses } => {
                let deletion = self.deletions.asked(run, loses.as_ref(), &self.runs);
                return Ok((MachineAnswer::Deletion { deletion }, None));
            }
        };
        let trees = self.openers.trees(run, &self.runs);
        Ok((MachineAnswer::Trees { trees }, news))
    }

    fn outputs(
        &self,
        run: &RunKey,
        part: Option<WantedOutput>,
        here: &Here,
    ) -> io::Result<MachineAnswer> {
        let journal = self.runs.journal(run);
        let outputs = Outputs::of(&journal.records());
        let asked = part.map(|wanted| wanted.number);
        // Listed first: an output that is said to have ended is then read to its end.
        let told = outputs.told(
            |stage| journal.is_at_work(stage, here.is_driven(run)),
            asked,
        )?;
        let part = part.and_then(|wanted| {
            outputs.part(wanted).unwrap_or_else(|error| {
                tracing::debug!(%error, %run, "an output could not be read");
                None
            })
        });
        Ok(MachineAnswer::Outputs {
            outputs: RunOutputs::last_of(told, asked).map_err(io::Error::other)?,
            part,
        })
    }

    /// What became of the trees members asked for since this was last asked. One that nobody needs any
    /// more is removed meanwhile.
    pub fn tree_news(&mut self) -> Vec<(RunKey, TreeNews)> {
        let news = self.openers.news(&self.runs);
        self.openers.clear(&self.runs);
        news
    }
}
