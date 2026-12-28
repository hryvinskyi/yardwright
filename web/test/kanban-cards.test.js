import assert from 'node:assert/strict';
import { test } from 'node:test';

import { parseBoard } from '../src/kanban-cards.js';
import { ContractError } from '../src/shape.js';

const FORMS = {
  modules: [], environments: [], work_types: [], severities: [], repositories: [], areas: [], labels: [{ name: 'bug', colour: 'red', items: 2 }], tracker: null,
};

/** @param {Record<string, unknown>} over */
const body = (over) => ({
  me: 'alice',
  writable: true,
  history_days: 14,
  history_cut: false,
  forms: FORMS,
  taken: [],
  cards: [{
    id: 7,
    ticket: { label: '#7', title: '#7', main: { href: '/ui/kanban/items/7', outside: false }, out: null, out_name: '' },
    title: 'Round the totals',
    labels: [],
    priority: 2,
    place: 0,
    created: { iso: '2026-03-01T08:00:00Z' },
    changed: { iso: '2026-03-01T08:00:00Z' },
    parent: null,
    subtasks: null,
    areas: [],
    column: 'ready',
    claim: null,
    run: null,
    done: null,
    reasons: [],
    question: false,
    closed_in_tracker: false,
    pulls: [],
    ...over,
  }],
});

test('a label of a card has the colour the project gave it, and is gray once the project has it no more', () => {
  const [card] = parseBoard(body({ labels: ['bug', 'old'] })).cards;
  assert.deepEqual(card?.labels, [{ name: 'bug', colour: 'red' }, { name: 'old', colour: 'gray' }]);
});

test('an answer of another shape is refused, naming where it differs', () => {
  assert.equal(parseBoard(body({})).cards.length, 1);
  /** @type {[Record<string, unknown>, string][]} */
  const broken = [
    [{ column: 'someday' }, '$.cards[0].column'],
    [{ reasons: [{ kind: 'mood' }] }, '$.cards[0].reasons[0].kind'],
    [{ run: { run: 'r-0123456789ab', state: 'dreaming', held_up: false, round: 1, checks: null, pipeline: null } }, '$.cards[0].run.state'],
    [{ run: { run: 'r-0123456789ab', state: 'checking', held_up: false, round: 1, checks: null, pipeline: null, machine: { id: 'a11' } } }, '$.cards[0].run.machine.host'],
    [{ run: { run: 'r-0123456789ab', state: 'checking', held_up: false, round: 1, checks: null, pipeline: null, machine: null } }, '$.cards[0].run.started'],
    [{ areas: [{ label: 'billing', full: 'api:billing', href: 'https://example.com/' }] }, '$.cards[0].areas[0].href'],
    [{ created: { iso: 'long ago' } }, '$.cards[0].created.iso'],
    [{ parent: { id: 40, title: 'Refunds' } }, '$.cards[0].parent.ticket'],
    [{ subtasks: { done: 2 } }, '$.cards[0].subtasks.of'],
    [{ qa: { words: 'QA passed', tone: 'merry' } }, '$.cards[0].qa.tone'],
    [{ done: { by: { handle: 'bob', initials: 'BO', colour: 2, href: '/ui/claims' }, at: { iso: 'yesterday' } } }, '$.cards[0].done.at.iso'],
  ];
  for (const [over, path] of broken) {
    assert.throws(() => parseBoard(body(over)), (error) => error instanceof ContractError && error.message.includes(path), path);
  }
});
