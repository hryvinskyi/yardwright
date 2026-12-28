// @ts-check
/**
 * The board as the server answers it (`GET /ui/api/kanban`), parsed: who looks, what the forms
 * choose from, and a card for each item with the column its work stands in. The column is the
 * server's word for how far the work got; nothing here decides one.
 */

import { area, hold, moment, person, subtaskCount, ticket } from './kanban-references.js';
import { tally } from './kanban-changes.js';
import { coloured, projectLabel } from './kanban-labels.js';
import { pull } from './kanban-pulls.js';
import { qa } from './kanban-qa.js';
import { runMachine, standing } from './kanban-runs.js';
import { count, flag, id, list, nullable, oneOf, record, text } from './shape.js';

/** @typedef {'ready' | 'waiting' | 'working' | 'checks' | 'review' | 'needs_you' | 'qa' | 'history'} ColumnId */

/**
 * The claim on a card.
 * @typedef {object} Claim
 * @property {import('./kanban-references.js').Person} holder
 * @property {boolean} mine whether the viewer holds it
 * @property {boolean} byRun whether a run on the holder's machine made it
 * @property {boolean} silent whether nothing of its work has been heard for long
 * @property {Date} since
 */

/**
 * The managed run that works under the claim on a card, or worked under it last; or the one that is
 * being made ready for an item nobody has claimed yet.
 * @typedef {object} RunTag
 * @property {string} run
 * @property {import('./kanban-runs.js').Standing} standing
 * @property {import('./kanban-runs.js').RunMachine | null} machine when the viewer runs it and the
 *   machine said which one it is
 * @property {Date} started
 * @property {{ holder: import('./kanban-references.js').Person, mine: boolean } | null} runner whose it
 *   is while nobody has claimed the item; on a claimed one the claim says it
 * @property {import('./kanban-changes.js').Tally | null} changed how much it changed, when its machine
 *   said so
 * @property {import('./kanban-runs.js').Tended} tended what its machine says of it, which the board
 *   itself does not tell
 */

/**
 * Something that holds an item back: a hold somebody set, another item to be finished first, or an
 * area another member's claim holds. A hold is a `question` when a run at work on the item asked its
 * holder something: the run lifts it itself once it has read the answer. An area is handed over when
 * it is held for clean-up alone and no claim waits for it yet.
 * @typedef {{ kind: 'hold', hold: import('./kanban-references.js').Hold, question: boolean }
 *   | { kind: 'item', ticket: import('./kanban-references.js').Named }
 *   | {
 *       kind: 'area',
 *       area: import('./kanban-references.js').Area,
 *       holder: import('./kanban-references.js').Person,
 *       ticket: import('./kanban-references.js').Named,
 *       handsOver: boolean,
 *     }} Reason
 */

/**
 * The item another one is part of.
 * @typedef {{ id: number, ticket: import('./kanban-references.js').Named, title: string }} ParentTag
 */

/**
 * @typedef {object} Card
 * @property {number} id
 * @property {import('./kanban-references.js').Named} ticket
 * @property {string} title
 * @property {readonly import('./kanban-labels.js').Label[]} labels by name
 * @property {number} priority 0 to 4; lower is sooner
 * @property {number} place its place in the queue, whoever holds it: the smaller is sooner
 * @property {Date} created
 * @property {Date} changed when it last changed; what the machine of its claim reports by itself is no change
 * @property {ParentTag | null} parent the item it is part of, on the board or not
 * @property {{ done: number, of: number } | null} subtasks how many of its subtasks are done; `null`
 *   when there is none to count
 * @property {readonly import('./kanban-references.js').Area[]} areas
 * @property {ColumnId} column
 * @property {Claim | null} claim
 * @property {RunTag | null} run `null` too when its machine told nothing of it
 * @property {{ by: import('./kanban-references.js').Person, at: Date } | null} done
 * @property {readonly Reason[]} reasons
 * @property {boolean} question whether a run of the viewer's waits for their answer on it
 * @property {boolean} closedInTracker whether the tracker closed it while a claim still holds it
 * @property {import('./kanban-qa.js').Qa | null} qa what the last check of its work came to; `null` when
 *   it was not checked
 * @property {readonly import('./kanban-pulls.js').Pull[]} pulls its pull requests, the one its work stands
 *   in first
 */

/**
 * The items nobody holds that the project opens an issue for in its tracker without anyone asking:
 * every one, or those of these severities.
 * @typedef {{ always: boolean, severities: readonly string[] }} Tracker
 */

/**
 * The names the forms choose from.
 * @typedef {object} Choices
 * @property {readonly string[]} modules
 * @property {readonly string[]} environments
 * @property {readonly string[]} workTypes
 * @property {readonly string[]} severities
 * @property {readonly string[]} repositories
 * @property {readonly string[]} areas each `repository:area`
 * @property {readonly import('./kanban-labels.js').ProjectLabel[]} labels by name
 * @property {Tracker | null} tracker the tracker the project writes to
 */

/**
 * How an area stands that a claim made here does not simply get: another member's claim holds it and
 * keeps it; a claim waits for it already, and only one can; or it is held for clean-up alone, so that
 * a new claim takes it too and waits until it is handed over.
 * @typedef {'held' | 'waited' | 'handed_over'} Way
 */

/**
 * Such an area, with the claim that holds it or waits for it.
 * @typedef {object} TakenArea
 * @property {string} area `repository:area`
 * @property {Way} way
 * @property {import('./kanban-references.js').Person} holder
 * @property {import('./kanban-references.js').Named} ticket
 */

/**
 * @typedef {object} Board
 * @property {string} me the viewer's handle
 * @property {boolean} writable whether the viewer may change anything
 * @property {number} historyDays how many days back the completed items go
 * @property {boolean} historyCut whether the oldest completed in those days are left out
 * @property {Choices} choices
 * @property {readonly TakenArea[]} taken the areas a claim made here does not simply get
 * @property {readonly Card[]} cards
 */

/** @type {readonly ColumnId[]} */
const COLUMN_IDS = ['ready', 'waiting', 'working', 'checks', 'review', 'needs_you', 'qa', 'history'];

/** @type {import('./shape.js').Parse<Claim>} */
const claim = (value, path) => {
  const raw = record(value, path);
  return {
    holder: person(raw.holder, `${path}.holder`),
    mine: flag(raw.mine, `${path}.mine`),
    byRun: flag(raw.by_run, `${path}.by_run`),
    silent: flag(raw.silent, `${path}.silent`),
    since: moment(raw.since, `${path}.since`),
  };
};

/**
 * How each kind of reason is parsed.
 * @type {{ [K in Reason['kind']]: (raw: Record<string, unknown>, path: string) => Extract<Reason, { kind: K }> }}
 */
const REASONS = {
  hold: (raw, path) => ({ kind: 'hold', hold: hold(raw.hold, `${path}.hold`), question: flag(raw.question, `${path}.question`) }),
  item: (raw, path) => ({ kind: 'item', ticket: ticket(raw.ticket, `${path}.ticket`) }),
  area: (raw, path) => ({
    kind: 'area',
    area: area(raw.area, `${path}.area`),
    holder: person(raw.holder, `${path}.holder`),
    ticket: ticket(raw.ticket, `${path}.ticket`),
    handsOver: flag(raw.hands_over, `${path}.hands_over`),
  }),
};

/** @type {readonly Reason['kind'][]} */
const REASON_KINDS = ['hold', 'item', 'area'];

/** @type {import('./shape.js').Parse<Reason>} */
const reason = (value, path) => {
  const raw = record(value, path);
  return REASONS[oneOf(REASON_KINDS)(raw.kind, `${path}.kind`)](raw, path);
};

/** @type {import('./shape.js').Parse<RunTag>} */
const runTag = (value, path) => {
  const raw = record(value, path);
  return {
    run: text(raw.run, `${path}.run`),
    standing: standing(raw, path),
    machine: nullable(runMachine)(raw.machine, `${path}.machine`),
    started: moment(raw.started, `${path}.started`),
    changed: nullable(tally)(raw.changed, `${path}.changed`),
    runner: raw.holder === undefined
      ? null
      : { holder: person(raw.holder, `${path}.holder`), mine: flag(raw.mine, `${path}.mine`) },
    tended: 'unknown',
  };
};

/** @type {import('./shape.js').Parse<ParentTag>} */
const parentTag = (value, path) => {
  const raw = record(value, path);
  return { id: id(raw.id, `${path}.id`), ticket: ticket(raw.ticket, `${path}.ticket`), title: text(raw.title, `${path}.title`) };
};

/**
 * A card; the answer names its labels, and the project says their colours.
 * @param {readonly import('./kanban-labels.js').Label[]} labels the project's
 * @returns {import('./shape.js').Parse<Card>}
 */
const card = (labels) => (value, path) => {
  const raw = record(value, path);
  return {
    id: id(raw.id, `${path}.id`),
    ticket: ticket(raw.ticket, `${path}.ticket`),
    title: text(raw.title, `${path}.title`),
    labels: coloured(list(text)(raw.labels, `${path}.labels`), labels),
    priority: count(raw.priority, `${path}.priority`),
    place: count(raw.place, `${path}.place`),
    created: moment(raw.created, `${path}.created`),
    changed: moment(raw.changed, `${path}.changed`),
    parent: nullable(parentTag)(raw.parent, `${path}.parent`),
    subtasks: nullable(subtaskCount)(raw.subtasks, `${path}.subtasks`),
    areas: list(area)(raw.areas, `${path}.areas`),
    column: oneOf(COLUMN_IDS)(raw.column, `${path}.column`),
    claim: nullable(claim)(raw.claim, `${path}.claim`),
    run: nullable(runTag)(raw.run, `${path}.run`),
    done: nullable((tag, at) => {
      const done = record(tag, at);
      return { by: person(done.by, `${at}.by`), at: moment(done.at, `${at}.at`) };
    })(raw.done, `${path}.done`),
    reasons: list(reason)(raw.reasons, `${path}.reasons`),
    question: flag(raw.question, `${path}.question`),
    closedInTracker: flag(raw.closed_in_tracker, `${path}.closed_in_tracker`),
    qa: nullable(qa)(raw.qa, `${path}.qa`),
    pulls: list(pull)(raw.pulls, `${path}.pulls`),
  };
};

/** @type {readonly Way[]} */
const WAYS = ['held', 'waited', 'handed_over'];

/** @type {import('./shape.js').Parse<TakenArea>} */
const takenArea = (value, path) => {
  const raw = record(value, path);
  return {
    area: text(raw.area, `${path}.area`),
    way: oneOf(WAYS)(raw.way, `${path}.way`),
    holder: person(raw.holder, `${path}.holder`),
    ticket: ticket(raw.ticket, `${path}.ticket`),
  };
};

/** @type {import('./shape.js').Parse<Tracker>} */
const tracker = (value, path) => {
  const raw = record(value, path);
  return {
    always: flag(raw.always, `${path}.always`),
    severities: list(text)(raw.severities, `${path}.severities`),
  };
};

/** @type {import('./shape.js').Parse<Choices>} */
const choices = (value, path) => {
  const raw = record(value, path);
  const names = (/** @type {string} */ field) => list(text)(raw[field], `${path}.${field}`);
  return {
    modules: names('modules'),
    environments: names('environments'),
    workTypes: names('work_types'),
    severities: names('severities'),
    repositories: names('repositories'),
    areas: names('areas'),
    labels: list(projectLabel)(raw.labels, `${path}.labels`),
    tracker: nullable(tracker)(raw.tracker, `${path}.tracker`),
  };
};

/**
 * The board an answer holds.
 * @param {unknown} body the parsed JSON
 * @returns {Board}
 * @throws {import('./shape.js').ContractError} when the answer is not of the board's shape
 */
export function parseBoard(body) {
  const raw = record(body, '$');
  const forms = choices(raw.forms, '$.forms');
  return {
    me: text(raw.me, '$.me'),
    writable: flag(raw.writable, '$.writable'),
    historyDays: count(raw.history_days, '$.history_days'),
    historyCut: flag(raw.history_cut, '$.history_cut'),
    choices: forms,
    taken: list(takenArea)(raw.taken, '$.taken'),
    cards: list(card(forms.labels))(raw.cards, '$.cards'),
  };
}
