/** Cards as the tests of the board hold them: an open item that can start now, unless told otherwise. */

/** @param {string} href */
const inside = (href) => ({ href, outside: false });

export const alice = { handle: 'alice', initials: 'AL', colour: 1, href: '/ui/claims?q=alice' };
export const bob = { handle: 'bob', initials: 'BO', colour: 2, href: '/ui/claims?q=bob' };

export const billing = { label: 'billing', full: 'api:billing', href: '/ui/areas/api:billing' };

/** Two labels of the project. @type {import('../src/kanban-labels.js').Label} */
export const bug = { name: 'bug', colour: 'red' };
/** @type {import('../src/kanban-labels.js').Label} */
export const ui = { name: 'ui', colour: 'teal' };

/** @param {number} id */
export const ticket = (id) => ({ label: `#${id}`, title: `#${id}`, main: inside(`/ui/kanban/items/${id}`), out: null });

/** A pull request by its short name and its full one. @param {string} label @param {string} title @returns {import('../src/kanban-references.js').Named} */
export const named = (label, title) => ({ label, title, main: { href: 'https://github.com/acme/widgets/pull/7', outside: true }, out: null });

/** An open pull request of a card. @param {string} title its full name @param {Partial<import('../src/kanban-pulls.js').Pull>} [over] @returns {import('../src/kanban-pulls.js').Pull} */
export const pullOf = (title, over = {}) => ({ pr: named(title.slice(title.lastIndexOf('/') + 1), title), state: 'open', ...over });

/** @param {Partial<import('../src/kanban-cards.js').Card>} [over] @returns {import('../src/kanban-cards.js').Card} */
export const card = (over = {}) => ({
  id: 7,
  ticket: ticket(over.id ?? 7),
  title: 'Round the totals',
  labels: [],
  priority: 2,
  place: 0,
  created: new Date('2026-03-01T08:00:00Z'),
  changed: new Date('2026-03-01T08:00:00Z'),
  parent: null,
  subtasks: null,
  areas: [],
  column: 'ready',
  claim: null,
  run: null,
  done: null,
  reasons: [],
  question: false,
  closedInTracker: false,
  qa: null,
  pulls: [],
  ...over,
});

/** @param {Partial<import('../src/kanban-cards.js').Claim>} [over] @returns {import('../src/kanban-cards.js').Claim} */
export const claim = (over = {}) => ({
  holder: alice,
  mine: true,
  byRun: false,
  silent: false,
  since: new Date('2026-03-01T10:00:00Z'),
  ...over,
});

/** @param {Partial<import('../src/kanban-runs.js').Standing>} [over] @returns {import('../src/kanban-runs.js').Standing} */
export const standing = (over = {}) => ({ state: 'implementing', heldUp: false, round: 1, checks: null, place: null, ...over });

/** The key of the run the samples are about. */
export const RUN = 'r-0123456789ab';

/** The machine it works on, as the run names it. */
export const MAC = { id: '00000000000000000000000000000a11', host: 'alice-mac' };

/**
 * A run on a card, of which its machine says nothing, unless told otherwise.
 * @param {Partial<import('../src/kanban-runs.js').Standing>} [over]
 * @param {Partial<import('../src/kanban-cards.js').RunTag>} [tag]
 * @returns {import('../src/kanban-cards.js').RunTag}
 */
export const run = (over = {}, tag = {}) => ({
  run: RUN, standing: standing(over), machine: MAC, started: new Date('2026-03-01T09:30:00Z'), runner: null, changed: null, tended: 'unknown', ...tag,
});

/** Agents of a machine a run can work with, under this profile. @param {string | null} profile @param {string | null} [model] @returns {import('../src/kanban-control.js').Pair} */
export const pair = (profile, model = null) => ({
  profile, does: { program: 'Some Agent', model, effort: null }, reviews: { program: 'Other Agent', model: null, effort: 'high' }, unreviewed: null, why: null,
});

/** A machine that listens, with room. @param {Partial<import('../src/kanban-control.js').Machine>} [over] @returns {import('../src/kanban-control.js').Machine} */
export const machine = (over = {}) => ({
  listener: 'a11ce000a11ce000a11ce000a11ce000', id: MAC.id, host: MAC.host, repository: 'api', room: 2, resting: [], lacks: [], agents: [], pipelines: [], showsSetup: true, takesCommands: true, namesFiles: false, beginsFrom: false, endsAndChecks: false, keepsCandidates: false, version: null, newerVersion: null, ...over,
});

/** What the viewer asked the machine above to do with item 7. @param {Partial<import('../src/kanban-control.js').Order>} [over] @returns {import('../src/kanban-control.js').Order} */
export const order = (over = {}) => ({
  id: 6, kind: 'start', item: 7, run: null, listener: machine().listener, host: MAC.host, standing: 'waiting', why: null, asked: null, ...over,
});

/**
 * What is known of the machines that listen and of what they were asked.
 * @param {readonly import('../src/kanban-control.js').Machine[]} machines
 * @param {readonly import('../src/kanban-control.js').Order[]} [orders]
 * @param {import('../src/kanban-control.js').Known['status']} [status]
 * @returns {import('../src/kanban-control.js').Known}
 */
export const known = (machines, orders = [], status = 'shown') => ({ status, machines, orders });

/**
 * A hold: one a person lifts, or one that lifts when another item is merged.
 * @param {boolean} needsPerson
 * @param {{ id?: number, question?: boolean }} [over]
 * @returns {Extract<import('../src/kanban-cards.js').Reason, { kind: 'hold' }>}
 */
export const held = (needsPerson, { id = 3, question = false } = {}) => ({
  kind: 'hold',
  question,
  hold: {
    id,
    needsPerson,
    label: needsPerson ? 'Needs a person' : 'Until another item is merged',
    item: needsPerson ? null : ticket(9),
    detail: null,
    text: [{ text: 'which rate counts', link: null }],
    set: new Date('2026-03-01T09:00:00Z'),
  },
});

/**
 * What bob's check came to: `words`, and a hold of this id that waits for a person.
 * @param {string} words
 * @param {Partial<import('../src/kanban-qa.js').Qa>} [over]
 * @returns {import('../src/kanban-qa.js').Qa}
 */
export const checked = (words, over = {}) => ({
  label: { words, drawn: 'tag', tone: 'plain' },
  standing: 'current',
  note: null,
  commit: null,
  summary: [{ text: 'The invoice shows two addresses', link: null }],
  by: bob,
  at: new Date('2026-03-01T11:00:00Z'),
  hold: null,
  ...over,
});

/** @type {Extract<import('../src/kanban-cards.js').Reason, { kind: 'area' }>} */
export const areaTaken = { kind: 'area', area: billing, holder: bob, ticket: ticket(5), handsOver: false };

/** @param {readonly import('../src/kanban-cards.js').Card[]} cards @returns {import('../src/kanban-cards.js').Board} */
export const board = (cards) => ({
  me: 'alice',
  writable: true,
  historyDays: 14,
  historyCut: false,
  choices: {
    modules: [], environments: [], workTypes: [], severities: [], repositories: ['api'], areas: ['api:billing'], labels: [], tracker: null,
  },
  taken: [],
  cards,
});

/** An open item nobody holds. @param {Partial<import('../src/kanban-item.js').Item>} [over] @returns {import('../src/kanban-item.js').Item} */
export const item = (over = {}) => ({
  id: 7,
  digest: 'd16e5700'.repeat(8),
  fields: { title: 'Round the totals', priority: 2, severity: null, module: null, environment: null, workType: null, summary: '' },
  ticket: ticket(over.id ?? 7),
  title: [{ text: 'Round the totals', link: null }],
  stage: 'Ready',
  qa: null,
  holding: { kind: 'words', words: 'Nobody' },
  published: null,
  details: [],
  labels: [],
  areas: [],
  files: [],
  createdBy: alice,
  trackerAuthor: null,
  created: new Date('2026-03-01T08:00:00Z'),
  summary: null,
  holds: [],
  parent: null,
  subtasks: [],
  subtaskCount: null,
  waitsFor: [],
  holdsBack: [],
  links: [],
  pullRequests: [],
  branches: [],
  evidence: [],
  runs: [],
  notes: [],
  notesLeftOut: 0,
  following: false,
  history: [],
  historyGoesOn: false,
  ...over,
});

/** A run of alice's in the window of its item. @param {Partial<import('../src/kanban-item.js').Run>} [over] @returns {import('../src/kanban-item.js').Run} */
export const itemRun = (over = {}) => ({
  run: RUN,
  holder: alice,
  mine: true,
  name: null,
  marks: { turned: 1, isNew: false, pinned: false, archived: false },
  note: null,
  standing: standing({ state: 'waiting_for_person' }),
  machine: MAC,
  spending: null,
  agentSession: null,
  sessions: [],
  sessionNames: new Map(),
  wishes: null,
  turns: [],
  returns: [],
  reason: null,
  story: null,
  started: new Date('2026-03-01T09:30:00Z'),
  ended: null,
  steps: 'none',
  began: null,
  drift: null,
  pipeline: null,
  ...over,
});

/** A turn of a run, in its first session and in force, unless told otherwise. @param {number} number @param {Partial<import('../src/kanban-turns.js').Turn>} [over] @returns {import('../src/kanban-turns.js').Turn} */
export const turn = (number, over = {}) => ({
  number, session: 1, at: new Date(Date.UTC(2026, 2, 1, 10, number)), canBring: true, leftTalk: false, leftWork: false, ...over,
});

/**
 * That a run went back, after this turn had ended.
 * @param {number} number
 * @param {import('../src/kanban-turns.js').Place} to
 * @param {number} after
 * @param {boolean} [canBring]
 * @returns {import('../src/kanban-turns.js').Return}
 */
export const goneBack = (number, to, after, canBring = true) => ({ number, at: new Date(Date.UTC(2026, 2, 1, 10, after, number)), to, canBring });

/** A text of a step that is told whole. @param {string} start @returns {import('../src/kanban-steps.js').StepText} */
export const text = (start) => ({ start, leftOut: 0, end: '' });

/**
 * The steps of a run, numbered from 1, each written down a second after the one before.
 * @param {...object} bodies what happened in each
 * @returns {import('../src/kanban-steps.js').Step[]}
 */
export const stepsOf = (...bodies) => bodies.map((body, at) => ({
  seq: at + 1,
  at: new Date(Date.UTC(2026, 2, 1, 10, 0, at + 1)),
  turn: null,
  body: /** @type {import('../src/kanban-steps.js').StepBody} */ (body),
}));
