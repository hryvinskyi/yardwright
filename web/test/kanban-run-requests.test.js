import assert from 'node:assert/strict';
import { test } from 'node:test';

import { parseBoard } from '../src/kanban-cards.js';
import { filledWith } from '../src/kanban-filled.js';
import { saidOf } from '../src/kanban-outcomes.js';
import { changeOf } from '../src/kanban-requests.js';
import { MAC, RUN } from './kanban-sample.js';

const SUBJECT = { id: 7, label: 'widgets#7' };
const LISTENER = 'a11ce000a11ce000a11ce000a11ce000';
const SEEN = 'd16e5700'.repeat(8);

/** @type {[string, import('../src/kanban-requests.js').Ask, [string, string][], import('../src/kanban-requests.js').Change | null][]} */
const SENT = [
  [
    'an item given to agents is asked of the machine chosen, with the areas added and what the person read of it',
    'claim',
    [['who', 'agents'], ['listener', LISTENER], ['area', 'web:cart'], ['seen', SEEN], ['pipeline', '']],
    { method: 'POST', path: '/run-orders', body: { kind: 'start', item: 7, areas: ['web:cart'], listener: LISTENER, seen: SEEN } },
  ],
  [
    'a branch to work from, the profile of the agents and the pipeline are named only when the person chose them',
    'claim',
    [['who', 'agents'], ['listener', LISTENER], ['seen', SEEN], ['base', 'release/2'], ['profile', 'quick'], ['pipeline', 'plan']],
    { method: 'POST', path: '/run-orders', body: { kind: 'start', item: 7, areas: [], listener: LISTENER, seen: SEEN, base: 'release/2', profile: 'quick', pipeline: 'plan' } },
  ],
  [
    'a start names the pull request it begins from as the person saw it, the branch and how it opens its own',
    'claim',
    [
      ['who', 'agents'], ['listener', LISTENER], ['seen', SEEN], ['from_pull', 'acme/widgets#12'], ['from_head', 'a'.repeat(40)], ['from_way', 'beside'], ['fork_code', 'yes'],
      ['branch', 'alice/round'], ['opens', 'draft'],
    ],
    {
      method: 'POST',
      path: '/run-orders',
      body: {
        kind: 'start', item: 7, areas: [], listener: LISTENER, seen: SEEN,
        from: { pull: { pr: 'acme/widgets#12', head: 'a'.repeat(40), way: 'beside', agreed: { their_branch: false, fork_code: true } } },
        branch: 'alice/round', opens: 'draft',
      },
    },
  ],
  ['a claim that does not say who works on it sends nothing', 'claim', [['area', 'web:cart']], null],
  ['a stop names the run, and not the item', 'stop', [['run', RUN]], { method: 'POST', path: '/run-orders', body: { kind: 'stop', run: RUN } }],
  ['going on names the run', 'resume', [['run', RUN]], { method: 'POST', path: '/run-orders', body: { kind: 'resume', run: RUN } }],
  ['bringing the base in names the run', 'bring-in-base', [['run', RUN]], { method: 'POST', path: '/run-orders', body: { kind: 'bring_in_base', run: RUN } }],
  ['publishing what a run left names the run', 'publish', [['run', RUN]], { method: 'POST', path: '/run-orders', body: { kind: 'publish', run: RUN } }],
  [
    'another target names the branch',
    'retarget',
    [['run', RUN], ['base', ' release/2 ']],
    { method: 'POST', path: '/run-orders', body: { kind: 'retarget', run: RUN, base: 'release/2' } },
  ],
  [
    'a target that was changed on GitHub is said to be there already',
    'retarget',
    [['run', RUN], ['base', 'release/2'], ['moved', 'yes']],
    { method: 'POST', path: '/run-orders', body: { kind: 'retarget', run: RUN, base: 'release/2', moved: true } },
  ],
  ['no target is sent without a branch', 'retarget', [['run', RUN], ['base', '']], null],
  [
    'going on from the commits of others names the one the person saw',
    'go-on-from',
    [['run', RUN], ['head', 'b'.repeat(40)]],
    { method: 'POST', path: '/run-orders', body: { kind: 'go_on_from', run: RUN, head: 'b'.repeat(40) } },
  ],
  ['nothing goes on without a commit', 'go-on-from', [['run', RUN], ['head', '']], null],
  [
    'words for an agent name its run, their pictures, and the words they take the place of when there are any',
    'tell',
    [['run', RUN], ['instead_of', 'w-1'], ['picture', 'p-1'], ['text', 'Keep the old button']],
    { makes: true, method: 'PUT', path: `/runs/${RUN}/words`, body: { text: 'Keep the old button', instead_of: 'w-1', pictures: ['p-1'] } },
  ],
  [
    'words that take the place of none say nothing of it, and words without pictures say so',
    'tell',
    [['run', RUN], ['instead_of', ''], ['text', 'Yes']],
    { makes: true, method: 'PUT', path: `/runs/${RUN}/words`, body: { text: 'Yes', pictures: [] } },
  ],
  [
    'words ask for a new session and for other agents',
    'tell',
    [['run', RUN], ['instead_of', ''], ['text', 'Yes'], ['wish', 'new_session'], ['wish', 'agents:fast']],
    { makes: true, method: 'PUT', path: `/runs/${RUN}/words`, body: { text: 'Yes', pictures: [], wish: { new_session: true, agents: { profile: 'fast' } } } },
  ],
  [
    'words ask for the usual agents of the machine by no name',
    'tell',
    [['run', RUN], ['instead_of', ''], ['text', 'Yes'], ['wish', 'agents:']],
    { makes: true, method: 'PUT', path: `/runs/${RUN}/words`, body: { text: 'Yes', pictures: [], wish: { agents: { profile: null } } } },
  ],
  [
    'a form in which nothing more is asked for takes away what was',
    'tell',
    [['run', RUN], ['instead_of', 'w-1'], ['text', 'Yes'], ['wish', 'nothing']],
    { makes: true, method: 'PUT', path: `/runs/${RUN}/words`, body: { text: 'Yes', instead_of: 'w-1', pictures: [], wish: null } },
  ],
  ['words are taken back by their key', 'untell', [['run', RUN], ['key', 'w&1']], { method: 'DELETE', path: `/runs/${RUN}/words?key=w%261` }],
  ['a name is kept with its run', 'name-run', [['run', RUN], ['name', ' Checkout, second try ']], { method: 'PATCH', path: `/runs/${RUN}`, body: { name: 'Checkout, second try' } }],
  ['a name that was emptied is taken away', 'name-run', [['run', RUN], ['name', '']], { method: 'PATCH', path: `/runs/${RUN}`, body: { name: '' } }],
  ['a name is kept with a session of its run', 'name-session', [['run', RUN], ['session', '2'], ['name', ' Another try ']], { method: 'PATCH', path: `/runs/${RUN}`, body: { session_names: { 2: 'Another try' } } }],
  ['a note is kept with its run, and changes nothing else that is kept of it', 'note-run', [['run', RUN], ['text', 'Ask bob first']], { method: 'PATCH', path: `/runs/${RUN}`, body: { note: 'Ask bob first' } }],
  ['a request is taken back by its number', 'withdraw', [['order', '6']], { method: 'DELETE', path: '/run-orders/6' }],
];

for (const [name, ask, entries, change] of SENT) {
  test(name, () => {
    assert.deepEqual(changeOf(ask, SUBJECT, filledWith(entries), []), change);
  });
}

test('what a request came to is said of the machine that does it, and never that the person holds the item', () => {
  const body = { order: { id: 6, host: 'alice-mac' } };
  assert.equal(saidOf('claim', SUBJECT, body, filledWith([]), String), 'alice-mac starts widgets#7.');
  assert.equal(saidOf('stop', SUBJECT, body, filledWith([]), String), 'alice-mac stops the run of widgets#7.');
  assert.equal(saidOf('resume', SUBJECT, body, filledWith([]), String), 'alice-mac goes on with widgets#7.');
  assert.equal(saidOf('bring-in-base', SUBJECT, body, filledWith([]), String), 'alice-mac brings the base into the branch of widgets#7.');
  assert.equal(saidOf('publish', SUBJECT, body, filledWith([]), String), 'alice-mac checks what the run of widgets#7 left, and then publishes it.');
  assert.equal(saidOf('retarget', SUBJECT, body, filledWith([['base', 'release/2']]), String), 'alice-mac takes the pull request of widgets#7 to release/2.');
  assert.equal(saidOf('go-on-from', SUBJECT, body, filledWith([]), String), 'alice-mac checks the new commits of widgets#7, and the run goes on from them.');
});

test('a card names the machine of its run to the member who runs it, and whose run it is while nobody has claimed the item', () => {
  const holder = { handle: 'bob', initials: 'BO', colour: 3, href: '/ui/claims?who=bob' };
  const runOf = (/** @type {Record<string, unknown>} */ over) => parseBoard({
    me: 'alice',
    writable: true,
    history_days: 14,
    history_cut: false,
    forms: { modules: [], environments: [], work_types: [], severities: [], repositories: [], areas: [], labels: [], tracker: null },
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
      run: { run: RUN, state: 'preparing', held_up: false, round: 1, checks: null, pipeline: null, started: { iso: '2026-03-01T09:30:00Z' }, ...over },
      done: null,
      reasons: [],
      question: false,
      closed_in_tracker: false,
      pulls: [],
    }],
  }).cards[0]?.run;

  assert.deepEqual(runOf({ machine: null, holder, mine: false })?.runner, { holder, mine: false });
  assert.deepEqual(runOf({ machine: MAC })?.machine, MAC);
  assert.equal(runOf({ machine: MAC })?.runner, null, 'on a claimed card the claim says whose it is');
});
