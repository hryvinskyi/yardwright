// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { machineAsker } from '../src/kanban-machine.js';
import { openOutputs } from '../src/kanban-output-feed.js';
import { openTrees, treeAt } from '../src/kanban-tree-feed.js';
import { settle } from './kanban-harness.js';
import { bell, machineOf as machine } from './machine-by-hand.js';

/** @typedef {import('../src/kanban-machine.js').Want} Want */
/** @typedef {import('../src/kanban-machine.js').Heard} Heard */
/** @typedef {import('../src/kanban-machine-answer.js').Output} Output */
/** @typedef {import('../src/kanban-machine-answer.js').OpenedTree} OpenedTree */

/** @param {number} number @param {Partial<Output>} [over] @returns {Output} */
const output = (number, over = {}) => ({
  number, program: 'unit', stage: 'checking', round: 1, stream: 'all', size: 4, isKept: true, began: new Date(0), ended: new Date(1), end: 'passed', ...over,
});

/** @param {readonly Output[]} outputs @param {{ number: number, from: number, text: string } | null} [part] @returns {Heard} */
const told = (outputs, part = null) => ({
  kind: 'answered',
  answer: { kind: 'outputs', outputs, part: part === null ? null : { ...part, to: part.from + part.text.length } },
});

/** @param {OpenedTree} opened @param {string | null} [own] @returns {Heard} */
const treesTold = (opened, own = null) => ({ kind: 'answered', answer: { kind: 'trees', trees: { own, opened } } });

function reading() {
  const there = machine();
  /** @type {import('../src/kanban-output-feed.js').OutputsState[]} */
  const states = [];
  const feed = openOutputs({ ...there.deps, onChange: (state) => states.push(state) }, 'r-1');
  const now = () => {
    const last = states.at(-1);
    assert.ok(last !== undefined);
    return last;
  };
  return { ...there, feed, now, text: () => now().held?.parts.map(({ text }) => text).join('') };
}

test('the end of what failed is read first, then what comes before it, and nothing more is asked', async () => {
  const { feed, wants, hears, ring, waits, now, text } = reading();
  const outputs = [output(1), output(2, { end: 'failed', size: 9 })];
  feed.show(null, false);
  await hears(told(outputs));
  await ring();
  await hears(told(outputs, { number: 2, from: 5, text: 'tail' }));
  assert.deepEqual(waits(), []);
  feed.older();
  assert.equal(now().readingOlder, true);
  await hears(told(outputs, { number: 2, from: 0, text: 'head ' }));
  assert.deepEqual([text(), now().readingOlder], ['head tail', false]);
  feed.older();
  assert.deepEqual(wants(), [
    { want: 'outputs' },
    { want: 'outputs', part: { number: 2, place: 'end' } },
    { want: 'outputs', part: { number: 2, place: { before: 5 } } },
  ]);
});

test('what a program at work prints is read on until it ended and all of it is there', async () => {
  const { feed, wants, hears, ring, waits, text } = reading();
  const works = (/** @type {number} */ size) => [output(1, { end: null, ended: null, size })];
  feed.show(1, false);
  await hears(told(works(2), { number: 1, from: 0, text: 'ab' }));
  assert.deepEqual(waits(), [2000]);
  await ring();
  await hears(told(works(9), { number: 1, from: 2, text: 'cd' }));
  assert.deepEqual(waits(), [0], 'more of it is there');
  await ring();
  await hears(told(works(9), { number: 1, from: 4, text: '' }));
  assert.deepEqual(waits(), [2000], 'the rest of a letter is still to come');
  await ring();
  await hears(told([output(1, { size: 5 })], { number: 1, from: 4, text: 'e' }));
  assert.deepEqual([text(), waits()], ['abcde', []]);
  assert.deepEqual(wants().map((want) => ('part' in want ? want.part?.place : null)), ['end', { after: 2 }, { after: 4 }, { after: 4 }]);
});

test('an output that ran far ahead is shown from its end again', async () => {
  const { feed, wants, hears, ring, text } = reading();
  const works = (/** @type {number} */ size) => [output(1, { end: null, ended: null, size })];
  feed.show(1, false);
  await hears(told(works(2), { number: 1, from: 0, text: 'ab' }));
  await ring();
  await hears(told(works(3_000_000), { number: 1, from: 2, text: 'cd' }));
  await ring();
  assert.deepEqual(wants().at(-1), { want: 'outputs', part: { number: 1, place: 'end' } });
  await hears(told(works(3_000_000), { number: 1, from: 2_999_998, text: 'yz' }));
  assert.equal(text(), 'yz');
});

test('whoever reads above the end keeps all that was read, and is taken on from there', async () => {
  const { feed, wants, hears, ring, now, waits } = reading();
  const mega = 1024 * 1024;
  const works = (/** @type {number} */ size) => [output(1, { end: null, ended: null, size })];
  const chunk = (/** @type {number} */ from) => ({ number: 1, from, text: 'x'.repeat(4 * mega) });
  const begins = () => now().held?.parts[0]?.from;
  feed.show(1, false);
  await hears(told(works(9 * mega), chunk(5 * mega)));
  feed.readsAbove(true);
  feed.older();
  await hears(told(works(9 * mega), chunk(mega)));
  await ring();
  await hears(told(works(30 * mega), chunk(9 * mega)));
  assert.equal(begins(), mega, 'what was read back stays');
  await ring();
  assert.deepEqual(wants().at(-1), { want: 'outputs', part: { number: 1, place: { after: 13 * mega } } }, 'nothing is left out');
  await hears(told(works(30 * mega), chunk(13 * mega)));
  await ring();
  assert.deepEqual(wants().at(-1), { want: 'outputs' }, 'the page holds enough');
  await hears(told(works(31 * mega)));
  assert.deepEqual([now().isGone, begins(), waits()], [false, mega, [2000]]);
  feed.readsAbove(false);
  assert.deepEqual(wants().at(-1), { want: 'outputs', part: { number: 1, place: 'end' } });
});

test('whoever comes back without naming an output is shown the one that says most by then', async () => {
  const { feed, hears, ring, now, wants } = reading();
  feed.show(null, true);
  await hears(told([output(1)]));
  await ring();
  await hears(told([output(1)], { number: 1, from: 0, text: 'done' }));
  const later = [output(1), output(2, { end: null, ended: null })];
  await ring();
  await hears(told(later, { number: 1, from: 4, text: '' }));
  feed.show(null, true);
  await ring();
  await hears(told(later, { number: 1, from: 4, text: '' }));
  assert.equal(now().chosen, 1, 'nothing changes under whoever reads');
  feed.stop();
  feed.show(null, true);
  await hears(told(later, { number: 1, from: 4, text: '' }));
  assert.deepEqual([now().chosen, now().held], [2, null]);
  await ring();
  assert.deepEqual(wants().at(-1), { want: 'outputs', part: { number: 2, place: 'end' } });
  await hears(told(later, { number: 2, from: 0, text: 'more' }));
  feed.show(1, true);
  await hears(told(later, { number: 1, from: 0, text: 'done' }));
  feed.show(null, true);
  await hears(told(later, { number: 1, from: 4, text: '' }));
  assert.equal(now().chosen, 2, 'also when the way led back from one that was named');
});

test('while the run works its list is asked for again, and nothing once nobody looks', async () => {
  const { feed, asks, hears, ring, waits } = reading();
  feed.show(1, true);
  await hears(told([output(1)], { number: 1, from: 0, text: 'done' }));
  assert.deepEqual(waits(), [5000]);
  await ring();
  feed.stop();
  assert.deepEqual([asks.at(-1)?.signal.aborted, waits()], [true, []]);
  feed.show(1, true);
  assert.equal(asks.length, 3);
});

test('another output is asked for in place of the one that is read', async () => {
  const { feed, asks, hears, now, text } = reading();
  feed.show(1, false);
  feed.show(2, false);
  assert.equal(asks[0]?.signal.aborted, true);
  await hears(told([output(1)]));
  assert.deepEqual([now().isGone, text()], [true, undefined]);
});

test('a machine that does not answer is asked again after a while, as a busy server is, and a run nobody has is not', async () => {
  const { feed, asks, hears, ring, waits, now, seen } = reading();
  feed.show(1, false);
  await hears(told([output(1)], { number: 1, from: 0, text: 'done' }));
  feed.again();
  await hears({ kind: 'nobody' });
  assert.deepEqual([now().status, now().outputs?.length, waits()], ['nobody', 1, [10_000]]);
  seen.hidden = true;
  await ring();
  assert.deepEqual([asks.length, waits()], [2, [1000]], 'nobody sees the page');
  seen.hidden = false;
  await ring();
  await hears({ kind: 'missing' });
  assert.deepEqual([now().status, waits()], ['missing', []]);
  feed.again();
  await hears({ kind: 'busy' });
  assert.deepEqual([now().status, waits()], ['busy', [10_000]]);
  feed.again();
  await hears({ kind: 'signed-out' });
  assert.deepEqual([now().status, seen.signedOut, waits()], ['signed-out', 1, []]);
});

test('a tree is asked for until the machine answers, and then looked at until it is there', async () => {
  const { deps, wants, hears, ring, waits } = machine();
  /** @type {string[]} */
  const seen = [];
  const feed = openTrees({ ...deps, onChange: ({ status, trees }) => seen.push(`${status} ${trees?.opened.standing ?? ''}`) }, 'r-1');
  feed.again();
  assert.deepEqual(wants(), [], 'nobody wanted to know');
  feed.look();
  await hears(treesTold({ standing: 'closed', why: null }));
  assert.deepEqual(waits(), []);
  feed.open();
  await hears(treesTold({ standing: 'opening', path: '/w/r-1-open' }));
  await ring();
  await hears(treesTold({ standing: 'open', path: '/w/r-1-open', at: 'a', isReady: true, holdsChanges: false, why: null }));
  assert.deepEqual(waits(), []);
  feed.close();
  await hears({ kind: 'silent' });
  feed.look();
  await hears({ kind: 'failed' });
  assert.deepEqual(waits(), [60_000, 10_000], 'it is wanted for a minute after the last ask');
  await ring();
  await hears({ kind: 'nobody' });
  await ring();
  assert.deepEqual(wants().map(({ want }) => want), ['trees', 'open_tree', 'trees', 'close_tree', 'close_tree', 'close_tree', 'trees']);
  assert.deepEqual(seen, ['reading ', 'shown closed', 'reading closed', 'shown opening', 'shown open', 'reading open', 'silent open', 'reading open', 'failed open', 'nobody open']);
});

test('a tree is not removed a second time by somebody who only looks at it later', async () => {
  const { deps, wants, hears, ring, waits } = machine();
  const feed = openTrees({ ...deps, onChange: () => {} }, 'r-1');
  const last = () => wants().at(-1)?.want;
  feed.close();
  feed.stop();
  feed.look();
  assert.equal(last(), 'trees', 'the machine hears of the first ask also when nobody waits for its answer');
  feed.close();
  await hears({ kind: 'given-up' });
  await ring();
  assert.equal(last(), 'trees', 'the page was hidden meanwhile');
  feed.close();
  await hears({ kind: 'silent' });
  feed.stop();
  assert.deepEqual(waits(), [60_000]);
  await ring();
  feed.look();
  assert.equal(last(), 'trees', 'the ask came to nothing long ago');
  assert.deepEqual(waits(), []);
});

test('a tree is wanted no more once the session ended: nothing was asked, or the machine hears of it all the same', async () => {
  for (const kind of /** @type {const} */ (['signed-out', 'cut-off'])) {
    const { deps, wants, hears, waits } = machine();
    const feed = openTrees({ ...deps, onChange: () => {} }, 'r-1');
    feed.close();
    await hears({ kind });
    assert.deepEqual(waits(), [], kind);
    feed.look();
    assert.deepEqual(wants().map(({ want }) => want), ['close_tree', 'trees'], kind);
  }
});

test('why the server refuses to ask is told until the machine tells something', async () => {
  const refusal = /** @type {const} */ ({ kind: 'refused', says: 'Reload the page.' });
  const { feed, hears, now } = reading();
  feed.show(1, false);
  await hears(refusal);
  assert.deepEqual([now().status, now().says], ['refused', 'Reload the page.']);
  feed.again();
  await hears(told([output(1)], { number: 1, from: 0, text: 'done' }));
  assert.equal(now().says, null);

  const { deps, hears: treesHear } = machine();
  /** @type {(string | null)[]} */
  const says = [];
  const trees = openTrees({ ...deps, onChange: (state) => says.push(state.says) }, 'r-1');
  trees.look();
  await treesHear(refusal);
  trees.look();
  assert.deepEqual(says, [null, 'Reload the page.', null]);
});

test('the tree a run works in is asked about again, since it goes with the work', async () => {
  const { deps, hears, waits } = machine();
  const feed = openTrees({ ...deps, onChange: () => {} }, 'r-1');
  feed.look();
  await hears(treesTold({ standing: 'none', why: null }, '/w/r-1'));
  assert.deepEqual(waits(), [10_000]);
  feed.stop();
  assert.deepEqual(waits(), []);
});

test('a changed file is opened in the tree the run works in, or in the owner’s while it is at the same commit', () => {
  const none = /** @type {const} */ ({ standing: 'none', why: null });
  const open = /** @type {const} */ ({ standing: 'open', path: '/w/r-1-open', at: 'c0de', isReady: true, holdsChanges: false, why: null });
  assert.deepEqual(treeAt({ own: '/w/r-1', opened: none }, 'c0de'), { path: '/w/r-1', elsewhere: null });
  assert.deepEqual(treeAt({ own: null, opened: open }, 'c0de'), { path: '/w/r-1-open', elsewhere: null });
  assert.deepEqual(treeAt({ own: null, opened: open }, '4ead'), { path: null, elsewhere: 'c0de' });
  assert.deepEqual(treeAt({ own: null, opened: { standing: 'closed', why: null } }, 'c0de'), { path: null, elsewhere: null });
});

/** @typedef {import('../src/kanban-gateway.js').ReadOutcome<import('../src/kanban-machine-answer.js').MachineAnswer | null>} Read */

/** A door whose answers are given in their order. @param {import('../src/kanban-gateway.js').ChangeOutcome} made @param {Read[]} [reads] */
function door(made, reads = []) {
  const { timer, ring } = bell();
  const seen = { hidden: false };
  /** @type {unknown[]} */
  const calls = [];
  const ask = machineAsker({
    timer,
    hidden: () => seen.hidden,
    gateway: {
      send: async (change) => {
        calls.push(change);
        return made;
      },
      answer: async (run, ask) => {
        calls.push([run, ask]);
        return reads.shift() ?? { kind: 'failed' };
      },
    },
  });
  return { ask, ring, calls, seen };
}

test('an ask is made once and its answer read until it is there', async () => {
  const answer = { kind: /** @type {const} */ ('outputs'), outputs: [], part: null };
  const { ask, ring, calls } = door({ kind: 'ok', body: { ask: 7 } }, [{ kind: 'ok', value: null }, { kind: 'ok', value: answer }]);
  const heard = ask('r/1', { want: 'trees' }, new AbortController().signal);
  await settle();
  await ring();
  await ring();
  assert.deepEqual(await heard, { kind: 'answered', answer });
  assert.deepEqual(calls, [{ method: 'POST', path: '/runs/r%2F1/asks', body: { want: 'trees' } }, ['r/1', 7], ['r/1', 7]]);
});

test('why nobody answered is told apart', async (t) => {
  t.mock.method(console, 'error', () => {});
  const refused = (/** @type {string} */ code) => /** @type {const} */ ({ kind: 'refused', code, message: '', details: {} });
  const ok = /** @type {const} */ ({ kind: 'ok', body: { ask: 7 } });
  for (const [made, reads, kind] of /** @type {const} */ ([
    [refused('nobody_listens'), [], 'nobody'],
    [refused('not_found'), [], 'missing'],
    [refused('store_busy'), [], 'busy'],
    [refused('not_sent'), [], 'unsent'],
    [{ kind: 'unknown' }, [], 'failed'],
    [{ kind: 'signed-out' }, [], 'signed-out'],
    [{ kind: 'ok', body: {} }, [], 'failed'],
    [ok, [{ kind: 'missing' }], 'silent'],
    [ok, [{ kind: 'signed-out' }], 'cut-off'],
  ])) {
    const { ask, ring } = door(made, [...reads]);
    const heard = ask('r-1', { want: 'trees' }, new AbortController().signal);
    await settle();
    await ring();
    assert.deepEqual(await heard, { kind }, kind);
  }
});

test('what the server refuses to ask of a run as it stands is told in its own words', async () => {
  for (const code of ['starts_unsupported', 'run_not_over', 'run_pull_open']) {
    const { ask } = door({ kind: 'refused', code, message: 'run r-1 is not over', details: {} });
    assert.deepEqual(await ask('r-1', { want: 'delete_work' }, new AbortController().signal), { kind: 'refused', says: 'run r-1 is not over' });
  }
});

test('a refusal this page has no kind for is a refusal still, in the words the board has for it', async () => {
  for (const [code, says] of /** @type {const} */ ([
    ['something_new', 'The server says why.'],
    ['form_expired', 'This page is too old to change anything. Reload it and try again.'],
  ])) {
    const { ask } = door({ kind: 'refused', code, message: 'The server says why.', details: {} });
    assert.deepEqual(await ask('r-1', { want: 'trees' }, new AbortController().signal), { kind: 'refused', says });
  }
});

test('an ask that is given up is not read any more', async () => {
  const { ask, calls } = door({ kind: 'ok', body: { ask: 7 } });
  const own = new AbortController();
  const heard = ask('r-1', { want: 'trees' }, own.signal);
  await settle();
  own.abort();
  assert.deepEqual(await heard, { kind: 'given-up' });
  assert.equal(calls.length, 1);
});

test('nobody looks for an answer while the page is hidden, and the ask is made anew once it is seen', async () => {
  const { ask, ring: look, calls, seen: page } = door({ kind: 'ok', body: { ask: 7 } });
  const heard = ask('r-1', { want: 'trees' }, new AbortController().signal);
  await settle();
  page.hidden = true;
  await look();
  assert.deepEqual(await heard, { kind: 'given-up' });
  assert.equal(calls.length, 1);

  const { feed, wants, hears, waits, ring, seen } = reading();
  feed.show(1, false);
  seen.hidden = true;
  await hears({ kind: 'given-up' });
  assert.deepEqual(waits(), [1000]);
  await ring();
  assert.equal(wants().length, 1);
  seen.hidden = false;
  await ring();
  assert.deepEqual(wants(), [wants()[0], wants()[0]]);
});
