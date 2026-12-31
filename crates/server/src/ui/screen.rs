//! The screens of the pages: their names and addresses, and the kinds of event after which each reads
//! itself again.

use std::collections::BTreeSet;

/// The kinds of event that change the project's claims and holds: who holds what, the areas a
/// wide claim may edit in, the pull requests a claim waits in and the branch it works on.
const STATUS_CHANGES: &str = "claimed renewed taken_over released completed force_released \
     reserved wide_claimed wide_granted_by_ack granted grant_revoked review_started pr_merged \
     pr_closed pr_dropped review_ended completed_by_merge completed_by_close branch_recorded \
     area_handed_over wait_withdrawn claim_narrowed released_stale areas_returned areas_handed_on \
     claim_passed";

/// The kinds of event that change the items, the slots, the worktrees, the escalations, the overlaps
/// between claims, and the project itself with its people.
const PROJECT_CHANGES: &str = "item_created item_updated dependency_added dependency_removed \
     settings_changed slot_taken slot_renewed slot_queued slot_left slot_offered \
     slot_offer_lapsed slot_released slot_expired slot_force_released slot_stalled slot_resumed \
     slot_stall_taken_over escalated acked thread_started member_removed overlap_found \
     overlap_ordered footprint_changed yield_requested area_handed_over wait_withdrawn \
     claim_narrowed item_reopened worktree_taken worktree_released released_stale \
     areas_returned areas_handed_on item_changed item_moved hold_set hold_lifted note_added \
     note_changed note_removed file_attached file_removed linked unlinked item_dropped stage_changed evidence_given \
     qa_told item_published label_changed project_changed member_role_changed member_joined \
     project_ending project_kept candidate_moved";

/// The kinds of event that change the conversations: one started, written in, acknowledged,
/// deleted by an admin, or removed by the daily retention.
const MESSAGE_CHANGES: &str = "thread_started message_posted acked thread_deleted pruned";

/// The kinds of event the board reads itself again on, beyond those of every screen: where the
/// managed runs stand, the last commits of the pull requests, which say whether a check speaks of
/// the work, and the reactions to the notes of an item its window shows.
const BOARD_CHANGES: &str = "run_moved pr_head_changed note_reacted";

/// The kinds of event the agents' office reads itself again on, beyond those of every screen: where
/// the managed runs stand, and whether a check speaks of the work.
const OFFICE_CHANGES: &str = "run_moved pr_head_changed";

/// The kinds of event an item's page reads itself again on, beyond those of every screen.
const ITEM_PAGE_CHANGES: &str = "pr_head_changed note_reacted";

/// The kinds of event the project's page reads itself again on, beyond those of every screen.
const PROJECT_PAGE_CHANGES: &str = "invitation_made invitation_withdrawn";

/// A screen of the pages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    /// What needs the viewer now.
    Now,
    /// The board of everybody's work.
    Kanban,
    /// The agents at work, in their office.
    Agents,
    /// The claims.
    Claims,
    /// What waits to be claimed.
    Queue,
    /// The areas and who holds them.
    Areas,
    /// The candidates that were proposed for approval.
    Candidates,
    /// The conversations.
    Inbox,
    /// Questions from paused runs.
    Questions,
    /// The search over everything.
    Search,
    /// One item, read-only.
    Item,
    /// The project: who is in it, how it looks and its end.
    Project,
    /// What the viewer sets for their browser, and what their machines are set to.
    Settings,
    /// What the releases of yw brought.
    Releases,
    /// How the pages are used.
    Help,
}

impl Screen {
    /// The name the page's scripts know the screen by.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Now => "now",
            Self::Kanban => "kanban",
            Self::Agents => "agents",
            Self::Claims => "claims",
            Self::Queue => "queue",
            Self::Areas => "areas",
            Self::Candidates => "candidates",
            Self::Inbox => "inbox",
            Self::Questions => "questions",
            Self::Search => "search",
            Self::Item => "item",
            Self::Project => "project",
            Self::Settings => "settings",
            Self::Releases => "releases",
            Self::Help => "help",
        }
    }

    /// The address of the screen; an item's page is this address and the item's id.
    pub const fn path(self) -> &'static str {
        match self {
            Self::Now => "/ui/",
            Self::Kanban => "/ui/kanban",
            Self::Agents => "/ui/agents",
            Self::Claims => "/ui/claims",
            Self::Queue => "/ui/queue",
            Self::Areas => "/ui/areas",
            Self::Candidates => "/ui/candidates",
            Self::Inbox => "/ui/inbox",
            Self::Questions => "/ui/questions",
            Self::Search => "/ui/search",
            Self::Item => "/ui/items",
            Self::Project => "/ui/project",
            Self::Settings => "/ui/settings",
            Self::Releases => "/ui/new",
            Self::Help => "/ui/help",
        }
    }

    /// The screen's name in the navigation.
    pub fn label(self) -> &'static str {
        match self {
            Self::Now => tr!("Now"),
            Self::Kanban => tr!("Kanban"),
            Self::Agents => tr!("Agents"),
            Self::Claims => tr!("Claims"),
            Self::Queue => tr!("Queue"),
            Self::Areas => tr!("Areas"),
            Self::Candidates => tr!("Candidates"),
            Self::Inbox => tr!("Inbox"),
            Self::Questions => tr!("Questions"),
            Self::Search => tr!("Search"),
            Self::Item => tr!("Item"),
            Self::Project => tr!("Project"),
            Self::Settings => tr!("Settings"),
            Self::Releases => tr!("What is new"),
            Self::Help => tr!("Help"),
        }
    }

    /// The letter that goes to the screen after `g`; none for a screen the rail has no link to.
    pub const fn letter(self) -> Option<char> {
        match self {
            Self::Now => Some('n'),
            Self::Kanban => Some('k'),
            Self::Agents => Some('a'),
            Self::Claims => Some('c'),
            Self::Queue => Some('q'),
            Self::Areas => Some('r'),
            Self::Candidates => Some('d'),
            Self::Inbox => Some('i'),
            Self::Questions => Some('u'),
            Self::Project => Some('p'),
            Self::Settings => Some('s'),
            Self::Help => Some('h'),
            Self::Search | Self::Item | Self::Releases => None,
        }
    }

    /// Whether the screen shows a selected object beside its list.
    pub const fn has_inspector(self) -> bool {
        !matches!(
            self,
            Self::Now
                | Self::Kanban
                | Self::Agents
                | Self::Questions
                | Self::Search
                | Self::Item
                | Self::Project
                | Self::Settings
                | Self::Releases
                | Self::Help
        )
    }

    /// Whether nothing that happens in the project changes what the screen shows, so the refresh
    /// leaves its region as it is.
    pub const fn stands_still(self) -> bool {
        matches!(self, Self::Releases | Self::Help)
    }

    /// Whether a script of its own draws the screen and keeps it current, so the refresh that
    /// swaps the other screens' regions leaves its region as it is.
    pub const fn draws_itself(self) -> bool {
        matches!(
            self,
            Self::Kanban | Self::Agents | Self::Project | Self::Settings
        )
    }

    /// The kinds of event that change this screen alone, and nothing the rail shows.
    const fn own_changes(self) -> &'static str {
        match self {
            Self::Kanban => BOARD_CHANGES,
            Self::Agents => OFFICE_CHANGES,
            Self::Item => ITEM_PAGE_CHANGES,
            Self::Project => PROJECT_PAGE_CHANGES,
            Self::Now
            | Self::Claims
            | Self::Queue
            | Self::Areas
            | Self::Candidates
            | Self::Inbox
            | Self::Questions
            | Self::Search
            | Self::Settings
            | Self::Releases
            | Self::Help => "",
        }
    }
}

/// The kinds of event after which `screen` reads itself again, space separated, each once: those
/// that change the claims, the rest of the project and the conversations, and its own. Every screen
/// takes the first three, as the rail every screen carries counts the claims, what waits on Now and
/// the unread conversations.
pub fn changed_kinds(screen: Screen) -> String {
    let mut seen = BTreeSet::new();
    [
        STATUS_CHANGES,
        PROJECT_CHANGES,
        MESSAGE_CHANGES,
        screen.own_changes(),
    ]
    .iter()
    .flat_map(|kinds| kinds.split_whitespace())
    .filter(|kind| seen.insert(*kind))
    .collect::<Vec<_>>()
    .join(" ")
}

#[cfg(test)]
mod tests {
    use yw_domain::event::EventKind;

    use super::*;

    /// The name of every kind of event, read from the answer the derived parser of [`EventKind`]
    /// gives a name it does not know: the parser is generated from the enum, so it lists them all.
    fn every_kind_name() -> Vec<String> {
        let unknown = serde_json::json!({"kind": "no_such_kind", "payload": {}});
        let error = serde_json::from_value::<EventKind>(unknown)
            .err()
            .map(|error| error.to_string())
            .unwrap_or_default();
        let (_, listed) = error
            .split_once("expected one of ")
            .unwrap_or_else(|| panic!("{error}"));
        listed
            .split(", ")
            .map(|name| name.trim_matches('`').to_owned())
            .collect()
    }

    const ALL: [Screen; 15] = [
        Screen::Now,
        Screen::Kanban,
        Screen::Agents,
        Screen::Claims,
        Screen::Queue,
        Screen::Areas,
        Screen::Candidates,
        Screen::Inbox,
        Screen::Questions,
        Screen::Search,
        Screen::Item,
        Screen::Project,
        Screen::Settings,
        Screen::Releases,
        Screen::Help,
    ];

    /// The kinds that change nothing a screen or the rail shows.
    const UNSHOWN: [&str; 5] = [
        // A pending area's escalation time, which no screen shows.
        "yield_unescalated",
        // A machine's day counts, kept for admins and that member, shown on no screen.
        "hook_reported",
        // An agent's opinion of a refusal, shown on no screen.
        "feedback_given",
        // Whether a pull request merges cleanly, shown on no screen.
        "pr_state_reported",
        // A change of a document, which no screen shows.
        "document_changed",
    ];

    /// The kinds that change the project's own page alone.
    const INVITED: [&str; 2] = ["invitation_made", "invitation_withdrawn"];

    #[test]
    fn every_screen_refreshes_on_every_kind_of_event_that_changes_what_it_or_the_rail_shows() {
        let kinds = changed_kinds(Screen::Kanban);
        let listed: Vec<&str> = kinds.split(' ').collect();
        let refreshing: BTreeSet<&str> = listed.iter().copied().collect();
        assert_eq!(listed.len(), refreshing.len(), "each once: {kinds}");
        let names = every_kind_name();
        let every: BTreeSet<&str> = names.iter().map(String::as_str).collect();
        assert!(every.len() > UNSHOWN.len(), "{names:?}");
        for kind in UNSHOWN {
            assert!(every.contains(kind), "{kind} is a kind of event");
        }
        for &kind in &every {
            assert!(
                refreshing.contains(kind) != (UNSHOWN.contains(&kind) || INVITED.contains(&kind)),
                "{kind} is refreshed on or explicitly not shown, and not both"
            );
        }
        assert!(refreshing.is_subset(&every), "{kinds}");
        for kind in [
            "branch_recorded",
            "pr_dropped",
            "granted",
            "thread_deleted",
            "pruned",
            "message_posted",
        ] {
            assert!(refreshing.contains(kind), "{kind}");
        }
        for screen in ALL.into_iter().filter(|screen| *screen != Screen::Kanban) {
            let others = changed_kinds(screen);
            let missing: Vec<&str> = (listed.iter().copied())
                .filter(|kind| !others.split(' ').any(|other| other == *kind))
                .collect();
            let expected: &[&str] = match screen {
                Screen::Item => &["run_moved"],
                Screen::Agents => &["note_reacted"],
                _ => &["run_moved", "pr_head_changed", "note_reacted"],
            };
            assert_eq!(missing, expected, "{}", screen.name());
            let alone: Vec<&str> = (others.split(' '))
                .filter(|kind| !refreshing.contains(kind))
                .collect();
            let expected: &[&str] = match screen {
                Screen::Project => &INVITED,
                _ => &[],
            };
            assert_eq!(alone, expected, "{}", screen.name());
        }
    }

    #[test]
    fn five_screens_show_an_inspector_and_each_has_its_own_address() {
        let split: Vec<&str> = ALL
            .iter()
            .filter(|screen| screen.has_inspector())
            .map(|screen| screen.name())
            .collect();
        assert_eq!(split, ["claims", "queue", "areas", "candidates", "inbox"]);
        let paths: BTreeSet<&str> = ALL.iter().map(|screen| screen.path()).collect();
        assert_eq!(paths.len(), ALL.len());
    }
}
