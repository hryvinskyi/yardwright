//! The rows the store keeps of what members' machines and integrations reported.

use async_trait::async_trait;
use time::OffsetDateTime;

use yw_domain::ids::{MemberId, ProjectId};
use yw_domain::report::{DayCounts, HookReport, MachineId, ReportDay};
use yw_domain::review::PrRef;

use super::store::StoreResult;

/// What members' machines reported, one report per member, machine and day, and whether each pull
/// request an integration reported merges cleanly.
#[async_trait]
pub trait ReportRows: Send {
    /// The counts kept for the member's machine on the day.
    async fn hook_report(
        &mut self,
        project: ProjectId,
        member: MemberId,
        machine: &MachineId,
        day: ReportDay,
    ) -> StoreResult<Option<DayCounts>>;
    /// Stores the report, replacing the one of the same member, machine and day, the machine's
    /// name included.
    async fn save_hook_report(
        &mut self,
        project: ProjectId,
        report: &HookReport,
    ) -> StoreResult<()>;
    /// The reports of the days from `from` to `to`, both included, ordered by day, member and
    /// machine id.
    async fn hook_reports(
        &mut self,
        project: ProjectId,
        from: ReportDay,
        to: ReportDay,
    ) -> StoreResult<Vec<HookReport>>;
    /// Removes the reports of the days before `day`; answers how many went.
    async fn delete_hook_reports_before(
        &mut self,
        project: ProjectId,
        day: ReportDay,
    ) -> StoreResult<u64>;
    /// Whether the pull request merged cleanly when it was last reported, if it ever was.
    async fn pr_mergeable(&mut self, project: ProjectId, pr: &PrRef) -> StoreResult<Option<bool>>;
    /// Records whether the pull request merges cleanly, as reported at `at`, in place of what was
    /// reported before.
    async fn save_pr_mergeable(
        &mut self,
        project: ProjectId,
        pr: &PrRef,
        mergeable: bool,
        at: OffsetDateTime,
    ) -> StoreResult<()>;
    /// Forgets what was reported about the pull request, as if it never was.
    async fn forget_pr_mergeable(&mut self, project: ProjectId, pr: &PrRef) -> StoreResult<()>;
    /// Removes what was last reported before `before` about pull requests; answers how many went.
    async fn delete_pr_states_before(
        &mut self,
        project: ProjectId,
        before: OffsetDateTime,
    ) -> StoreResult<u64>;
}
