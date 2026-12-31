// @ts-check
/**
 * What the board shows: the board and the open item as last read, what is read of the run in its window,
 * where on the board the person is, the form they asked for, and what their machines do for it.
 */

import { NOBODY_ASKED } from './kanban-ask-desk.js';
import { UNREAD } from './kanban-brief.js';
import { NOTHING_READ } from './kanban-changes-feed.js';
import { NO_MARKS } from './kanban-marks.js';
import { NOTHING_HEARD } from './kanban-output-feed.js';
import { shownFirst } from './kanban-place.js';
import { NOT_ASKED as NO_STARTS } from './kanban-starts.js';
import { NOT_ASKED } from './kanban-tree-feed.js';

/** @typedef {import('./kanban-paths.js').RunPart} RunPart */

/**
 * The item whose window is open: being read, shown, not in this project, or not readable now.
 * @typedef {object} Opened
 * @property {number} id
 * @property {RunPart | null} part what of a run the window shows, or none
 * @property {'reading' | 'shown' | 'missing' | 'failed'} status
 * @property {import('./kanban-item.js').Item | null} item as last read
 */

/**
 * A form a person asked for: about which item, and what they picked with it — where in the queue a
 * dragged card was dropped, which hold to lift, which run is meant, or what a new item is part of.
 * @typedef {{ ask: import('./kanban-requests.js').Ask, id: number | null, pick: string }} Asked
 */

/**
 * A move that was refused.
 * @typedef {{ id: number, why: string, next: import('./kanban-moves.js').WayOn | null }} Refused
 */

/**
 * @typedef {object} KanbanState
 * @property {import('./kanban-cards.js').Board | null} board `null` until it is read
 * @property {boolean} failed whether the last read of the board failed
 * @property {boolean} isOver whether the session has ended
 * @property {import('./kanban-filter.js').Filter} filter
 * @property {import('./kanban-list.js').Layout} layout
 * @property {import('./kanban-hidden-columns.js').Hidden} hidden the columns the person keeps off the board
 * @property {import('./kanban-hidden-parts.js').Hidden} hiddenParts what of the cards the person does without
 * @property {Opened | null} opened
 * @property {import('./kanban-feed.js').FeedState | null} feed the steps of the run in the window;
 *   `null` until the item says that the run is the viewer's
 * @property {import('./kanban-changes-feed.js').Latest<import('./kanban-changes.js').Changes>} changes what the run in the window changed
 * @property {import('./kanban-changes-feed.js').Latest<import('./kanban-reviewers.js').Reviewers>} reviewers what its reviewers said
 * @property {import('./kanban-output-feed.js').OutputsState} outputs what its programs printed
 * @property {import('./kanban-tree-feed.js').TreesState} trees where its work is on its machine
 * @property {import('./kanban-control.js').Known} control what the viewer's machines do for the board
 * @property {Asked | null} asked
 * @property {boolean} looked whether the machines were read since the form that is open asked for them
 * @property {import('./kanban-brief.js').Brief} brief what the item says that the last form of a claim or of a copy shows
 * @property {import('./kanban-starts.js').StartsKnown} starts what a machine says that a run of the open form can begin from
 * @property {ReturnType<ReturnType<typeof import('./kanban-conflicts.js').createConflicts>['known']>} conflicts which files of a run's pull request conflict, once somebody asked
 * @property {ReturnType<ReturnType<typeof import('./kanban-delete-work.js').createDeletion>['known']>} deletion the dialog that deletes the work of a run
 * @property {Refused | null} refused
 * @property {import('./kanban-marks.js').Marks} marks the cards a person marked to do one thing with
 * @property {import('./kanban-together-sending.js').Together | null} together the form of what is done with the marked cards
 * @property {string} said the last thing done, for a moment
 * @property {{ card: number, turn: number }} focus the card to give the focus to, once per turn; an
 *   open window keeps it
 */

/**
 * What is shown before anything is read.
 * @param {{ href: string } & Pick<KanbanState, 'hidden' | 'hiddenParts' | 'control'>} given `href` is the address of the page
 * @returns {KanbanState}
 */
export const firstState = ({ href, hidden, hiddenParts, control }) => ({
  board: null,
  failed: false,
  isOver: false,
  ...shownFirst(href),
  hidden,
  hiddenParts,
  feed: null,
  changes: NOTHING_READ,
  reviewers: NOTHING_READ,
  outputs: NOTHING_HEARD,
  trees: NOT_ASKED,
  control,
  asked: null,
  looked: false,
  brief: UNREAD,
  starts: NO_STARTS,
  conflicts: NOBODY_ASKED,
  deletion: { of: null, told: NOBODY_ASKED },
  refused: null,
  marks: NO_MARKS,
  together: null,
  said: '',
  focus: { card: 0, turn: 0 },
});
