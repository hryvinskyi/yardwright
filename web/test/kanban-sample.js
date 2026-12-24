/** Cards as the tests of the board hold them: an open item that can start now, unless told otherwise. */

/** @param {string} href */
const inside = (href) => ({ href, outside: false });

export const alice = { handle: 'alice', initials: 'AL', colour: 1, href: '/ui/claims?q=alice' };
export const bob = { handle: 'bob', initials: 'BO', colour: 2, href: '/ui/claims?q=bob' };

export const billing = { label: 'billing', full: 'api:billing', href: '/ui/areas/api:billing' };

/** @param {number} id */
export const ticket = (id) => ({ label: `#${id}`, title: `#${id}`, main: inside(`/ui/kanban/items/${id}`), out: null });

/** @param {Partial<import('../src/kanban-cards.js').Card>} [over] @returns {import('../src/kanban-cards.js').Card} */
export const card = (over = {}) => ({
  id: 7,
  ticket: ticket(over.id ?? 7),
  title: 'Round the totals',
  priority: 2,
  areas: [],
  column: 'ready',
  claim: null,
  done: null,
  reasons: [],
  question: false,
  closedInTracker: false,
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

/** @type {Extract<import('../src/kanban-cards.js').Reason, { kind: 'area' }>} */
export const areaTaken = { kind: 'area', area: billing, holder: bob, ticket: ticket(5), handsOver: false };

/** @param {readonly import('../src/kanban-cards.js').Card[]} cards @returns {import('../src/kanban-cards.js').Board} */
export const board = (cards) => ({
  me: 'alice',
  writable: true,
  historyDays: 14,
  historyCut: false,
  choices: {
    modules: [], environments: [], workTypes: [], severities: [], repositories: ['api'], areas: ['api:billing'], tracker: null,
  },
  taken: [],
  cards,
});
