// @ts-check
/**
 * What the window of an item shows, as the server answers it (`GET /ui/api/kanban/items/{id}`),
 * parsed.
 */

import { stateOfPull } from './kanban-pulls.js';
import { area, branch, hold, linkedText, localPath, moment, person, pullRequest, subtaskCount, ticket } from './kanban-references.js';
import { label } from './kanban-labels.js';
import { currentSession, runSessions, sessionNames } from './kanban-context.js';
import { runMachine, standing } from './kanban-runs.js';
import { spending } from './kanban-spending.js';
import { story } from './kanban-story.js';
import { drift } from './kanban-drift.js';
import { beganWith } from './kanban-began.js';
import { qa } from './kanban-qa.js';
import { runTurns } from './kanban-turns.js';
import { runWishes } from './kanban-wishes.js';
import { runMarks } from './run-marks.js';
import { count, flag, id, list, nullable, oneOf, record, text } from './shape.js';

/**
 * The fields a member may change, as they are stored.
 * @typedef {object} Fields
 * @property {string} title
 * @property {number} priority
 * @property {string | null} severity
 * @property {string | null} module
 * @property {string | null} environment
 * @property {string | null} workType
 * @property {string} summary
 */

/**
 * Who holds the item, or in words where it stands when nobody does.
 * @typedef {{ kind: 'held', holder: import('./kanban-references.js').Person, host: string, since: Date, href: string }
 *   | { kind: 'words', words: string }} Holding
 */

/**
 * A reaction a note takes, whether anybody gave it or not.
 * @typedef {object} Reaction
 * @property {string} name in a request
 * @property {string} words
 * @property {readonly string[]} by the handles of those who gave it
 * @property {boolean} mine whether the viewer is one of them
 */

/**
 * A file of the item or of a comment on it.
 * @typedef {object} ItemFile
 * @property {number} id
 * @property {string} name
 * @property {string} kind what it holds, as the server found: `text`, a kind of picture, or `other`
 * @property {boolean} picture whether a page may show it as one
 * @property {number} size in bytes
 * @property {string} sizeWords
 * @property {import('./kanban-references.js').Person} by
 * @property {Date} at
 * @property {string} href where it is read
 * @property {boolean} mayRemove whether the viewer may remove it
 */

/**
 * @typedef {object} Note
 * @property {number} id
 * @property {import('./kanban-references.js').Person} author
 * @property {Date} at
 * @property {import('./kanban-references.js').LinkedText} text
 * @property {boolean} published whether it is also on the item's issue
 * @property {string | null} trackerAuthor the login it was written under there, when no member's
 * @property {Date | null} edited when its author last changed it
 * @property {readonly Reaction[]} reactions
 * @property {readonly ItemFile[]} files
 * @property {boolean} mayChange whether the viewer may change and delete it
 */

/**
 * An entry of the item's history.
 * @typedef {object} Entry
 * @property {Date} at
 * @property {import('./kanban-references.js').Person | null} who
 * @property {string} label
 * @property {string | null} reason
 * @property {readonly { field: string, before: string, after: string }[]} changes
 */

/**
 * A managed run that works on the item or worked on it.
 * @typedef {object} Run
 * @property {string} run
 * @property {import('./kanban-references.js').Person} holder
 * @property {boolean} mine whether the viewer runs it
 * @property {string | null} name what its member calls it
 * @property {import('./run-marks.js').RunMarks | null} marks what the viewer keeps of it, when they run it
 * @property {string | null} note theirs about it, when the viewer runs it
 * @property {import('./kanban-runs.js').Standing} standing
 * @property {import('./kanban-runs.js').RunMachine | null} machine when the viewer runs it and the
 *   machine said which one it is
 * @property {import('./kanban-spending.js').Spending | null} spending what it took so far, when the
 *   viewer runs it and the machine said that
 * @property {import('./kanban-context.js').AgentSession | null} agentSession the session its agent works
 *   in, when the viewer runs it and the machine said that
 * @property {import('./kanban-began.js').Began | null} began what it was started with, when the viewer runs it
 *   and the machine said that
 * @property {import('./kanban-drift.js').Drift | null} drift how its pull request on GitHub differs from what it knows
 *   of it, when the viewer runs it and the machine said so
 * @property {string | null} pipeline the name of the one it follows, when the machine said that
 * @property {readonly import('./kanban-context.js').AgentSession[]} sessions all it had, when the viewer
 *   runs it and the machine said that
 * @property {ReadonlyMap<number, string>} sessionNames what the viewer calls them, by their numbers
 * @property {import('./kanban-wishes.js').RunWishes | null} wishes what can be asked of it with words, when
 *   the viewer runs it and the machine told of its sessions
 * @property {readonly import('./kanban-turns.js').Turn[]} turns the last of its turns, as `wishes` is told
 * @property {readonly import('./kanban-turns.js').Return[]} returns the last times it went back, as `wishes` is told
 * @property {string | null} reason why it stopped or waits, when the viewer runs it
 * @property {import('./kanban-story.js').Story | null} story what the change it published is about, when
 *   the viewer is told that
 * @property {Date} started
 * @property {Date | null} ended
 * @property {'none' | 'kept' | 'removed' | null} steps what is left of what it did, step by step, when
 *   the viewer runs it
 */

/**
 * Another item this one relates to.
 * @typedef {object} Related
 * @property {number} id
 * @property {import('./kanban-references.js').Named} ticket
 * @property {string} title
 * @property {string} state where it stands, in words
 * @property {boolean} finished whether nothing is left to do on it
 */

/**
 * An item this one waits for; `imported` when the tracker says that it does, too.
 * @typedef {Related & { imported: boolean }} Blocker
 */

/**
 * A link to another item: how it relates to this one, in words, and the link as it was recorded.
 * @typedef {object} ItemLink
 * @property {string} relation
 * @property {import('./kanban-references.js').Named} other
 * @property {string} title of the other item
 * @property {number} from the item it was recorded on
 * @property {number} to
 * @property {string} kind
 * @property {boolean} removable
 */

/**
 * What a branch of the item's claim changes.
 * @typedef {object} Branch
 * @property {import('./kanban-references.js').Named} branch
 * @property {number} paths how many files it changes
 * @property {boolean} truncated whether it changes more than that
 * @property {string} base the branch its work goes into
 * @property {boolean} ofRun whether it is the branch a run of the claim works on, or would
 * @property {{ ahead: number, behind: number } | null} apart how many commits it has that its base does
 *   not, and the other way round; `null` when nobody measured it
 */

/**
 * @typedef {object} Item
 * @property {number} id
 * @property {string} digest what it says to do, for whoever asks for a run of it to name what they read
 * @property {Fields} fields
 * @property {import('./kanban-references.js').Named} ticket
 * @property {import('./kanban-references.js').LinkedText} title
 * @property {string} stage how far it got, in words
 * @property {import('./kanban-qa.js').Qa | null} qa what the last check of its work came to; `null` when
 *   it was not checked
 * @property {Holding} holding
 * @property {import('./kanban-references.js').Named | null} published its issue in the tracker
 * @property {readonly { label: string, value: string | null }[]} details
 * @property {readonly import('./kanban-labels.js').Label[]} labels by name
 * @property {readonly import('./kanban-references.js').Area[]} areas
 * @property {import('./kanban-references.js').Person} createdBy
 * @property {string | null} trackerAuthor
 * @property {Date} created
 * @property {import('./kanban-references.js').LinkedText | null} summary
 * @property {readonly import('./kanban-references.js').Hold[]} holds
 * @property {Related | null} parent the item it is part of
 * @property {readonly Related[]} subtasks in the order of the queue
 * @property {{ done: number, of: number } | null} subtaskCount
 * @property {readonly Blocker[]} waitsFor finished ones too
 * @property {readonly Related[]} holdsBack what waits for it
 * @property {readonly ItemLink[]} links
 * @property {readonly { pr: import('./kanban-references.js').Named, state: import('./kanban-pulls.js').Pull['state'], deployedTo: readonly string[], conflicts: boolean }[]} pullRequests
 * @property {readonly Branch[]} branches
 * @property {readonly {
 *   by: import('./kanban-references.js').Person,
 *   at: Date,
 *   head: import('./kanban-references.js').LinkedText,
 *   cut: boolean,
 * }[]} evidence
 * @property {readonly ItemFile[]} files its own, without those of its comments
 * @property {readonly Run[]} runs the one started last first
 * @property {readonly Note[]} notes the newest first
 * @property {number} notesLeftOut
 * @property {boolean} following whether the viewer follows it
 * @property {readonly Entry[]} history the newest first
 * @property {boolean} historyGoesOn whether older entries exist
 */

/** @type {import('./shape.js').Parse<Fields>} */
const fields = (value, path) => {
  const raw = record(value, path);
  const named = (/** @type {string} */ field) => nullable(text)(raw[field], `${path}.${field}`);
  return {
    title: text(raw.title, `${path}.title`),
    priority: count(raw.priority, `${path}.priority`),
    severity: named('severity'),
    module: named('module'),
    environment: named('environment'),
    workType: named('work_type'),
    summary: text(raw.summary, `${path}.summary`),
  };
};

/**
 * How each kind of holding is parsed.
 * @type {{ [K in Holding['kind']]: (value: unknown, path: string) => Extract<Holding, { kind: K }> }}
 */
const HOLDINGS = {
  held: (value, path) => {
    const raw = record(value, path);
    return {
      kind: 'held',
      holder: person(raw.holder, `${path}.holder`),
      host: text(raw.host, `${path}.host`),
      since: moment(raw.since, `${path}.since`),
      href: localPath(raw.href, `${path}.href`),
    };
  },
  words: (value, path) => ({ kind: 'words', words: text(value, path) }),
};

/** @type {readonly Holding['kind'][]} */
const HOLDING_KINDS = ['held', 'words'];

/** @type {import('./shape.js').Parse<Holding>} */
const holding = (value, path) => {
  const raw = record(value, path);
  return HOLDINGS[oneOf(HOLDING_KINDS)(raw.kind, `${path}.kind`)](raw.claim, `${path}.claim`);
};

/** @type {import('./shape.js').Parse<Reaction>} */
const reaction = (value, path) => {
  const raw = record(value, path);
  return {
    name: text(raw.reaction, `${path}.reaction`),
    words: text(raw.words, `${path}.words`),
    by: list(text)(raw.by, `${path}.by`),
    mine: flag(raw.mine, `${path}.mine`),
  };
};

/** @type {import('./shape.js').Parse<ItemFile>} */
const itemFile = (value, path) => {
  const raw = record(value, path);
  return {
    id: id(raw.id, `${path}.id`),
    name: text(raw.name, `${path}.name`),
    kind: text(raw.kind, `${path}.kind`),
    picture: flag(raw.picture, `${path}.picture`),
    size: count(raw.size, `${path}.size`),
    sizeWords: text(raw.size_words, `${path}.size_words`),
    by: person(raw.by, `${path}.by`),
    at: moment(raw.at, `${path}.at`),
    href: localPath(raw.href, `${path}.href`),
    mayRemove: flag(raw.may_remove, `${path}.may_remove`),
  };
};

/** @type {import('./shape.js').Parse<Note>} */
const note = (value, path) => {
  const raw = record(value, path);
  return {
    id: id(raw.id, `${path}.id`),
    author: person(raw.author, `${path}.author`),
    at: moment(raw.at, `${path}.at`),
    text: linkedText(raw.text, `${path}.text`),
    published: flag(raw.published, `${path}.published`),
    trackerAuthor: nullable(text)(raw.tracker_author, `${path}.tracker_author`),
    edited: nullable(moment)(raw.edited, `${path}.edited`),
    reactions: list(reaction)(raw.reactions, `${path}.reactions`),
    files: list(itemFile)(raw.files, `${path}.files`),
    mayChange: flag(raw.may_change, `${path}.may_change`),
  };
};

/** @type {readonly NonNullable<Run['steps']>[]} */
const LEFT = ['none', 'kept', 'removed'];

/** @type {import('./shape.js').Parse<string>} */
const pipelineName = (value, path) => text(record(value, path).name, `${path}.name`);

/** @type {import('./shape.js').Parse<Run>} */
const run = (value, path) => {
  const raw = record(value, path);
  return {
    run: text(raw.run, `${path}.run`),
    holder: person(raw.holder, `${path}.holder`),
    mine: flag(raw.mine, `${path}.mine`),
    name: nullable(text)(raw.name, `${path}.name`),
    marks: nullable(runMarks)(raw.marks, `${path}.marks`),
    note: nullable(text)(raw.note, `${path}.note`),
    standing: standing(raw, path),
    machine: nullable(runMachine)(raw.machine, `${path}.machine`),
    spending: nullable(spending)(raw.spending, `${path}.spending`),
    agentSession: nullable(currentSession)(raw.sessions, `${path}.sessions`),
    began: nullable(beganWith)(raw.began, `${path}.began`),
    drift: nullable(drift)(raw.drift ?? null, `${path}.drift`),
    pipeline: nullable(pipelineName)(raw.pipeline, `${path}.pipeline`),
    sessions: nullable(runSessions)(raw.sessions, `${path}.sessions`) ?? [],
    sessionNames: nullable(sessionNames)(raw.session_names, `${path}.session_names`) ?? new Map(),
    wishes: nullable(runWishes)(raw.sessions, `${path}.sessions`),
    ...(nullable(runTurns)(raw.sessions, `${path}.sessions`) ?? { turns: [], returns: [] }),
    reason: nullable(text)(raw.reason, `${path}.reason`),
    story: nullable(story)(raw.story, `${path}.story`),
    started: moment(raw.started_at, `${path}.started_at`),
    ended: nullable(moment)(raw.ended_at, `${path}.ended_at`),
    steps: nullable(oneOf(LEFT))(raw.steps, `${path}.steps`),
  };
};

/** @type {import('./shape.js').Parse<Entry>} */
const entry = (value, path) => {
  const raw = record(value, path);
  return {
    at: moment(raw.at, `${path}.at`),
    who: nullable(person)(raw.who, `${path}.who`),
    label: text(raw.label, `${path}.label`),
    reason: nullable(text)(raw.reason, `${path}.reason`),
    changes: list((change, at) => {
      const one = record(change, at);
      return {
        field: text(one.field, `${at}.field`),
        before: text(one.before, `${at}.before`),
        after: text(one.after, `${at}.after`),
      };
    })(raw.changes, `${path}.changes`),
  };
};

/** @type {import('./shape.js').Parse<Related>} */
const related = (value, path) => {
  const raw = record(value, path);
  return {
    id: id(raw.id, `${path}.id`),
    ticket: ticket(raw.ticket, `${path}.ticket`),
    title: text(raw.title, `${path}.title`),
    state: text(raw.state, `${path}.state`),
    finished: flag(raw.finished, `${path}.finished`),
  };
};

/**
 * The item an answer holds.
 * @param {unknown} body the parsed JSON
 * @returns {Item}
 * @throws {import('./shape.js').ContractError} when the answer is not of the item's shape
 */
export function parseItem(body) {
  const raw = record(body, '$');
  const page = record(raw.page, '$.page');
  const history = nullable(record)(page.history, '$.page.history');
  return {
    id: id(raw.id, '$.id'),
    digest: text(raw.digest, '$.digest'),
    fields: fields(raw.fields, '$.fields'),
    ticket: ticket(page.ticket, '$.page.ticket'),
    title: linkedText(page.title, '$.page.title'),
    stage: text(page.stage, '$.page.stage'),
    qa: nullable(qa)(page.qa, '$.page.qa'),
    holding: holding(page.claim, '$.page.claim'),
    published: nullable(ticket)(page.published, '$.page.published'),
    details: list((value, path) => {
      const field = record(value, path);
      return { label: text(field.label, `${path}.label`), value: nullable(text)(field.value, `${path}.value`) };
    })(page.fields, '$.page.fields'),
    labels: list(label)(page.labels, '$.page.labels'),
    areas: list(area)(page.areas, '$.page.areas'),
    createdBy: person(page.created_by, '$.page.created_by'),
    trackerAuthor: nullable(text)(page.tracker_author, '$.page.tracker_author'),
    created: moment(page.created, '$.page.created'),
    summary: nullable(linkedText)(page.summary, '$.page.summary'),
    holds: list(hold)(page.holds, '$.page.holds'),
    parent: nullable(related)(page.parent, '$.page.parent'),
    subtasks: list(related)(page.subtasks, '$.page.subtasks'),
    subtaskCount: nullable(subtaskCount)(page.subtask_count, '$.page.subtask_count'),
    waitsFor: list((value, path) => ({
      ...related(value, path),
      imported: flag(record(value, path).imported, `${path}.imported`),
    }))(page.waits_for, '$.page.waits_for'),
    holdsBack: list(related)(page.holds_back, '$.page.holds_back'),
    links: list((value, path) => {
      const row = record(value, path);
      return {
        relation: text(row.relation, `${path}.relation`),
        other: ticket(row.other, `${path}.other`),
        title: text(row.title, `${path}.title`),
        from: id(row.from, `${path}.from`),
        to: id(row.to, `${path}.to`),
        kind: text(row.kind, `${path}.kind`),
        removable: flag(row.removable, `${path}.removable`),
      };
    })(page.links, '$.page.links'),
    pullRequests: list((value, path) => {
      const row = record(value, path);
      return {
        pr: pullRequest(row.pr, `${path}.pr`),
        state: stateOfPull(row.state, `${path}.state`),
        deployedTo: list(text)(row.deployed_to, `${path}.deployed_to`),
        conflicts: flag(row.conflicts, `${path}.conflicts`),
      };
    })(page.pull_requests, '$.page.pull_requests'),
    branches: list((value, path) => {
      const row = record(value, path);
      return {
        branch: branch(row.branch, `${path}.branch`),
        paths: count(row.paths, `${path}.paths`),
        truncated: flag(row.truncated, `${path}.truncated`),
        base: text(row.base, `${path}.base`),
        ofRun: flag(row.of_run, `${path}.of_run`),
        apart: row.ahead === null || row.behind === null
          ? null
          : { ahead: count(row.ahead, `${path}.ahead`), behind: count(row.behind, `${path}.behind`) },
      };
    })(page.branches, '$.page.branches'),
    evidence: list((value, path) => {
      const row = record(value, path);
      return {
        by: person(row.by, `${path}.by`),
        at: moment(row.at, `${path}.at`),
        head: linkedText(row.head, `${path}.head`),
        cut: flag(row.cut, `${path}.cut`),
      };
    })(page.evidence, '$.page.evidence'),
    files: list(itemFile)(page.files, '$.page.files'),
    runs: list(run)(raw.runs, '$.runs'),
    notes: list(note)(page.notes, '$.page.notes'),
    notesLeftOut: count(page.notes_left_out, '$.page.notes_left_out'),
    following: flag(raw.following, '$.following'),
    history: history === null ? [] : list(entry)(history.rows, '$.page.history.rows'),
    historyGoesOn: history !== null && history.older !== null && history.older !== undefined,
  };
}
