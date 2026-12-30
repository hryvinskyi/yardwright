import assert from 'node:assert/strict';
import { test } from 'node:test';

import { AT_BASE, goesOnIn, markOf, moreOf, onAnother, pointRows, pointStops, runNote, secondOf } from '../src/kanban-start-point.js';
import { NOT_ASKED } from '../src/kanban-starts.js';
import { RUN, machine } from './kanban-sample.js';
import { listed, offeredPull, offeredRun, toldOf } from './kanban-starts-sample.js';

/** @typedef {import('../src/kanban-start-point.js').Point} Point */
/** @typedef {import('../src/kanban-starts.js').OfferedPull} OfferedPull */

const mac = machine({ beginsFrom: true });
const own = offeredPull({ isOwn: true });
const bobs = offeredPull({ author: 'bob' });
const fork = offeredPull({ author: 'bob', isFork: true });

/** A pull request that is picked in the list, and what the person agreed to for it. @param {OfferedPull} pull @param {boolean} [agrees] @returns {Point} */
const at = (pull, agrees = false) => ({ ...AT_BASE, kind: 'pull', pull, agreed: agrees ? markOf(pull) : null });

test('what was agreed to is for one pull request at one commit', () => {
  const agreed = at(fork, true);
  const stops = (/** @type {OfferedPull} */ pull) => pointStops({ ...agreed, pull }, toldOf({}), mac);
  assert.equal(stops(fork), null);
  assert.equal(stops({ ...fork, number: 13 }), 'Agree first that the code of #13 runs on alice-mac.');
  const moved = { ...fork, head: 'b'.repeat(40) };
  assert.notEqual(stops(moved), null);
  assert.notEqual(pointStops(agreed, toldOf({ pulls: listed([moved]) }), mac), null, 'it showed another commit when it was looked for again');
});

const typed = /** @type {Point} */ ({ ...AT_BASE, kind: 'pull', typed: '12' });

/** What a form says while the pull request typed into it stands so. @param {Partial<import('../src/kanban-starts.js').Look>} one */
const looking = (one) => pointStops(typed, { ...NOT_ASKED, one: { ...NOT_ASKED.one, sought: '12', ...one } }, mac);

/** @type {[string, string | null, RegExp][]} */
const STOPS = [
  ['no pull request is chosen', pointStops({ ...AT_BASE, kind: 'pull' }, toldOf({}), mac), /^Choose a pull request/],
  ['what is typed names none', pointStops({ ...typed, typed: 'round' }, toldOf({}), mac), /^Write the number/],
  ['the machine looks for the one that was typed', looking({ standing: 'asking' }), /is not read yet/],
  ['the machine did not find the one that was typed', looking({ standing: 'failed', why: 'gh is not signed in' }), /is not read yet/],
  ['the answer is about what was typed before', looking({ sought: '1', standing: 'told', pulls: [offeredPull({ number: 1 })] }), /is not read yet/],
  ['no run begins from the one that was typed', looking({ standing: 'told', pulls: [offeredPull({ whyNot: 'No branch is named bob/\u202Edeen.' })] }), /#12.*bob\/\[U\+202E\]deen\./],
  ['no run is chosen', pointStops({ ...AT_BASE, kind: 'run' }, toldOf({ runs: [offeredRun()] }), mac), /^Choose a run/],
  ['the runs are not read', pointStops({ ...AT_BASE, kind: 'run', run: RUN }, NOT_ASKED, mac), /not read yet/],
  ['the machine is too old for it', pointStops(at(own), toldOf({}), machine()), /yw on alice-mac is too old/],
];

for (const [when, stops, words] of STOPS) {
  test(`a start waits when ${when}`, () => {
    assert.match(stops ?? '', words);
  });
}

test('a start goes out from the base whatever the machine can do, from a pull request that was read, and from a run that is offered', () => {
  assert.equal(pointStops(AT_BASE, NOT_ASKED, machine()), null);
  assert.equal(pointStops(at(bobs), toldOf({}), mac), null);
  assert.equal(looking({ standing: 'told', pulls: [own] }), null);
  assert.equal(pointStops({ ...AT_BASE, kind: 'run', run: RUN }, toldOf({ runs: [offeredRun()] }), mac), null);
});

test('only the base is in reach on a machine whose yw is too old', () => {
  const reach = (/** @type {import('../src/kanban-control.js').Machine} */ on) => pointRows(on).filter(({ out }) => !out).map(({ kind }) => kind);
  assert.deepEqual(reach(mac), ['base', 'pull', 'run']);
  assert.deepEqual(reach(machine()), ['base']);
});

test('a second question is asked of a pull request of somebody else, and of any from a fork', () => {
  assert.deepEqual([own, bobs, fork, { ...fork, isOwn: true }].map(secondOf), [null, 'their_branch', 'fork_code', 'fork_code']);
});

test('nothing is asked of the pull request of a run that has one, and its base only where the run begins from its base', () => {
  const more = (/** @type {Point} */ point) => moreOf(point, toldOf({ runs: [offeredRun()] }));
  assert.deepEqual(more(AT_BASE), { hasBase: true });
  assert.deepEqual(more(at(bobs)), { hasBase: false });
  assert.deepEqual(more({ ...AT_BASE, kind: 'run', run: RUN }), { hasBase: false });
  assert.equal(more(at(own)), null);
  assert.equal(more(at(bobs, true)), null);
  assert.equal(more(typed), null, 'whose it is is not known yet');
});

test('the pull request a run goes on in is known by its full name where one was given, and else by its number on the machine chosen', () => {
  const named = /** @type {Point} */ ({ ...typed, typed: 'acme/widgets#12' });
  assert.deepEqual(goesOnIn(at(own), toldOf({}), mac), { number: 12, path: null, repositoryId: 'api' });
  assert.deepEqual(goesOnIn(typed, NOT_ASKED, null), { number: 12, path: null, repositoryId: null }, 'before it is read, and before a machine is chosen');
  assert.deepEqual(goesOnIn(named, NOT_ASKED, null), { number: 12, path: 'acme/widgets', repositoryId: null });
  const read = { ...NOT_ASKED, one: { ...NOT_ASKED.one, sought: named.typed, standing: /** @type {const} */ ('told'), pulls: [own] } };
  assert.deepEqual(goesOnIn(named, read, mac), { number: 12, path: 'acme/widgets', repositoryId: 'api' });
  assert.equal(goesOnIn(at(bobs), toldOf({}), mac), null);
  assert.equal(goesOnIn({ ...typed, typed: 'round' }, NOT_ASKED, mac), null);
  assert.equal(goesOnIn(AT_BASE, NOT_ASKED, mac), null);
});

test('on another machine nothing is agreed to, what was picked from the list of the first is gone, and what was named stays', () => {
  assert.deepEqual(onAnother(at(fork, true)), { ...AT_BASE, kind: 'pull' });
  const agreed = { agreed: markOf(fork) };
  assert.deepEqual(onAnother({ ...typed, ...agreed }), typed);
  assert.deepEqual(onAnother({ ...typed, ...agreed, isCopied: true }), { ...typed, isCopied: true });
  const copiedRun = /** @type {const} */ ({ ...AT_BASE, kind: 'run', run: RUN, isCopied: true });
  assert.deepEqual(onAnother(copiedRun), copiedRun);
  assert.equal(onAnother({ ...copiedRun, isCopied: false }).run, null);
});

test('of a run with a pull request it is said what its work lacks and what a merge into its branch does not do', () => {
  assert.match(runNote(offeredRun({ pull: 'acme/widgets#7' })), /did not publish is not in it.*does not complete the item/);
  assert.match(runNote(offeredRun()), /last commit/);
});
