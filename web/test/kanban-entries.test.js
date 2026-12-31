import assert from 'node:assert/strict';
import { test } from 'node:test';

import { doingNow, entriesOf, isUnderWay, linesChanged } from '../src/kanban-entries.js';
import { groupSizes, seenOf } from '../src/kanban-entry-filter.js';
import { standing, stepsOf, text } from './kanban-sample.js';

const called = (/** @type {string} */ call, over = {}) => (
  { kind: 'called', call, tool: 'Bash', does: 'run', title: `cargo test ${call}`, input: null, ...over }
);
const answered = (/** @type {string} */ call, over = {}) => ({ kind: 'answered', call, failed: false, exit: 0, refused: null, output: text('ok'), ...over });
const started = (/** @type {string} */ helper) => ({ kind: 'helper_started', helper, role: 'Explore', title: 'Find the rounding', task: text('Find it') });
const said = (/** @type {string} */ words) => ({ kind: 'said', text: text(words), review: null });
const told = { kind: 'told', text: text('Keep the cents') };
const entered = { kind: 'entered', state: 'implementing', round: 1, program: 'Some Agent' };

/** What a person reads of the steps, in short. @param {readonly import('../src/kanban-entries.js').Entry[]} entries */
const kinds = (entries) => entries.map(({ seq, what }) => `${seq} ${what.kind}`);

test('a call is one entry with its answer and the files it changed, also when others came between', () => {
  const edited = { kind: 'edited', call: 'c-2', path: 'src/round.rs', change: 'changed', diff: text('+a') };
  const entries = entriesOf(stepsOf(called('c-1'), called('c-2', { does: 'edit' }), edited, said('Both run'), answered('c-1', { failed: true, exit: 101, refused: 'can_allow' })), null);

  assert.deepEqual(kinds(entries), ['1 call', '2 call', '4 said']);
  const [first, second] = entries;
  assert.ok(first?.what.kind === 'call' && second?.what.kind === 'call');
  assert.deepEqual(first.what.answer, { failed: true, exit: 101, refused: 'can_allow', output: text('ok') });
  assert.equal(first.what.ended?.toISOString(), '2026-03-01T10:00:05.000Z');
  assert.deepEqual(second.what.edits.map(({ path }) => path), ['src/round.rs']);
});

test('an answer belongs to the latest call of its name, and one whose call is not read yet is left out', () => {
  const entries = entriesOf(stepsOf(answered('c-0'), called('c-1'), answered('c-1'), called('c-1'), answered('c-1', { failed: true })), null);
  assert.deepEqual(entries.map(({ what }) => what.kind === 'call' && what.answer?.failed), [false, true]);
});

test('a change no call is known of stands alone', () => {
  const edited = { kind: 'edited', call: 'c-9', path: 'src/fee.rs', change: 'added', diff: null };
  assert.deepEqual(kinds(entriesOf(stepsOf(edited), null)), ['1 edit']);
});

test('a helper is one entry to its agent, and to itself a task and a result', () => {
  const steps = stepsOf(started('h-1'), said('Looking'), { kind: 'helper_ended', helper: 'h-1', state: 'done', summary: text('In round.rs') });
  const [agents] = entriesOf(steps, null);
  assert.ok(agents?.what.kind === 'helper');
  assert.deepEqual(agents.what.end, { state: 'done', summary: text('In round.rs') });
  assert.deepEqual(kinds(entriesOf(steps, 'h-1')), ['1 task', '2 said', '3 result']);
});

test('what its person told the agent is a message among the others, also to a search', () => {
  const entries = entriesOf(stepsOf(said('I round'), told), null);
  assert.deepEqual(kinds(entries), ['1 said', '2 told']);
  assert.deepEqual(kinds(seenOf(entries, { group: 'messages', find: 'cents' })), ['2 told']);
});

test('a review is one entry in place of the words that tell it, a message among the others, and found by file, line and finding', () => {
  const review = { decision: 'revise', findings: [{ path: 'src/round.rs', line: 12, text: text('It rounds twice') }], leftOut: 0, onRequest: null };
  const entries = entriesOf(stepsOf(said('I round'), { kind: 'said', text: text('All of it in one text'), review }), null);

  assert.deepEqual(entries[1]?.what, { kind: 'review', review, asked: null });
  assert.deepEqual(kinds(seenOf(entries, { group: 'messages', find: '' })), ['1 said', '2 review']);
  for (const find of ['round.rs:12', 'rounds TWICE']) {
    assert.deepEqual(kinds(seenOf(entries, { group: 'all', find })), ['2 review'], find);
  }
});

test('a thought its program tells nothing of is no entry', () => {
  assert.deepEqual(entriesOf(stepsOf({ kind: 'thought', text: null, tookMs: null }), null), []);
});

test('a group keeps the lines that divide the work, and words are looked for in everything an entry holds', () => {
  const failed = { kind: 'checked', name: 'tests', passed: false, hadToFail: false, output: text('expected 3, was 2'), whole: null };
  const steps = stepsOf(entered, said('I round to the CENT'), called('c-1'), answered('c-1', { output: { start: 'head', leftOut: 9, end: 'in cents' } }), started('h-1'), failed);
  const entries = entriesOf(steps, null);

  /** @type {readonly [import('../src/kanban-entry-filter.js').Asked, readonly string[]][]} */
  const cases = [
    [{ group: 'all', find: '' }, ['1 state', '2 said', '3 call', '5 helper', '6 check']],
    [{ group: 'commands', find: '' }, ['1 state', '3 call', '6 check']],
    [{ group: 'helpers', find: ' ' }, ['1 state', '5 helper']],
    [{ group: 'all', find: 'cent' }, ['2 said', '3 call']],
    [{ group: 'commands', find: 'Cent' }, ['3 call']],
  ];
  for (const [asked, seen] of cases) {
    assert.deepEqual(kinds(seenOf(entries, asked)), seen, JSON.stringify(asked));
  }
  assert.deepEqual([...groupSizes(entries)], [['messages', 1], ['commands', 2], ['helpers', 1]]);
});

test('now is the last call or helper without an end, else the thinking since the last thing happened', () => {
  const now = (/** @type {object[]} */ ...bodies) => {
    const doing = doingNow(entriesOf(stepsOf(...bodies), null));
    return doing && [doing.on?.title ?? 'thinks', doing.since.getSeconds()];
  };
  assert.equal(now(), null);
  assert.deepEqual(now(entered, called('c-1'), called('c-2'), answered('c-2')), ['cargo test c-1', 2]);
  assert.deepEqual(now(entered, called('c-1'), answered('c-1')), ['thinks', 3]);
  assert.deepEqual(now(entered, started('h-1'), said('It looks')), ['Find the rounding', 2]);
  for (const gone of [entered, { kind: 'cut_off' }, { kind: 'lost' }]) {
    assert.deepEqual(now(called('c-1'), gone, said('Again')), ['thinks', 3], `the agent that made the call is gone: ${gone.kind}`);
  }
});

test('a call is left open by the agent that is gone, unless its answer is read after all', () => {
  const entries = entriesOf(stepsOf(called('c-1'), called('c-2'), { kind: 'cut_off' }, answered('c-2'), called('c-3')), null);
  assert.deepEqual(entries.map(({ what }) => what.kind === 'call' && isUnderWay(what)), [false, false, false, true]);
  assert.deepEqual(entries.map(({ what }) => what.kind === 'call' && what.ended !== null), [false, true, false, false]);
});

test('the lines of a change are counted only when all of it was told', () => {
  assert.deepEqual(linesChanged(text('@@ -1,2 +1,3 @@\n a\n-b\n+c\n+d\n')), { added: 2, removed: 1 });
  assert.equal(linesChanged({ start: '+a\n', leftOut: 4, end: '+b\n' }), null);
});
