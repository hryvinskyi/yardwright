import assert from 'node:assert/strict';
import { test } from 'node:test';

import { beganWith, goneFrom, likePicked, openedWith, pullPicked, settleLike, settledPoint } from '../src/kanban-start-like.js';
import { AT_BASE, NOT_ASKED } from '../src/kanban-start-point.js';
import { UNCHOSEN, startOffer } from '../src/kanban-start.js';
import { RUN, card, item, itemRun, known, machine, pair } from './kanban-sample.js';
import { listed, offeredPull, offeredRun, toldOf } from './kanban-starts-sample.js';

/** @typedef {import('../src/kanban-start-like.js').Began} Began */

const mac = machine({ beginsFrom: true, agents: [pair(null), pair('quick')], pipelines: [{ name: 'plan', title: 'A plan first', why: null }] });
const studio = machine({ listener: 'a11ce001a11ce001a11ce001a11ce001', id: '00000000000000000000000000000a12', host: 'alice-studio' });

/** @param {readonly import('../src/kanban-control.js').Machine[]} machines */
const offer = (machines) => startOffer({
  control: known(machines), card: card(), brief: { status: 'shown', item: item() }, board: { me: 'alice', taken: [] }, added: [], goesOnIn: null,
});

/** A run that was over, started with these. @param {Partial<Began> | null} began @param {string | null} [pipeline] */
const ended = (began, pipeline = 'plan') => itemRun({ began: began === null ? null : { base: null, profile: null, from: null, ...began }, pipeline });

test('what a run was started with is read, whichever of it there is', () => {
  assert.deepEqual(beganWith({}, '$'), { base: null, profile: null, from: null });
  assert.deepEqual(beganWith({ base: 'release/2', profile: 'quick', from: { pull: { number: 12, way: 'beside' } } }, '$'), {
    base: 'release/2', profile: 'quick', from: { kind: 'pull', number: 12, way: 'beside' },
  });
  assert.deepEqual(beganWith({ from: { run: RUN } }, '$').from, { kind: 'run', run: RUN });
});

test('a form opened for a run like another stands where that one began, and one opened for a pull request at that', () => {
  const opened = (/** @type {Partial<Began>} */ began) => openedWith(likePicked(RUN), item({ runs: [ended(began)] }));
  assert.equal(opened({ base: 'release/2' }).base, 'release/2');
  assert.deepEqual(opened({ from: { kind: 'pull', number: 12, way: 'go_on' } }).point, { ...AT_BASE, kind: 'pull', typed: '12', isCopied: true });
  assert.deepEqual(opened({ from: { kind: 'run', run: RUN } }).point, { ...AT_BASE, kind: 'run', run: RUN, isCopied: true });
  assert.deepEqual(openedWith(pullPicked(12), item()), { run: null, base: '', point: { ...AT_BASE, kind: 'pull', typed: '12' } });
  assert.deepEqual(openedWith('', item()), { run: null, base: '', point: AT_BASE });
});

test('a run like another gets its machine, its agents and its pipeline', () => {
  const like = settleLike(UNCHOSEN, offer([studio, mac]), ended({ profile: 'quick' }));
  assert.deepEqual(like, { who: 'agents', machine: mac, profile: 'quick', pipeline: 'plan' });
  const later = { ...like, profile: null };
  assert.deepEqual(settleLike(later, offer([studio, mac]), ended({ profile: 'quick' })), later, 'what the person chose since stands');
  assert.deepEqual(settleLike(UNCHOSEN, offer([studio, mac]), ended({}, null)).pipeline, null);
});

test('what is gone from the machine gives way to what it is set to', () => {
  const old = machine({ agents: [pair(null), { profile: 'quick', does: null, reviews: null, unreviewed: null, why: 'None is installed.' }] });
  assert.deepEqual(settleLike(UNCHOSEN, offer([old]), ended({ profile: 'quick' })), { who: 'agents', machine: old, profile: null, pipeline: null });
});

/** @type {[string, ReturnType<typeof ended>, readonly import('../src/kanban-control.js').Machine[], import('../src/kanban-control.js').Machine | null, readonly RegExp[]][]} */
const GONE = [
  ['nothing is gone', ended({ profile: 'quick' }), [mac], mac, []],
  ['the profile is gone', ended({ profile: 'slow' }), [mac], mac, [/profile slow/]],
  ['the pipeline is gone', ended({}, 'bug'), [mac], mac, [/pipeline bug/]],
  ['the machine does not listen', ended({}), [studio], null, [/alice-mac, which does not listen now/]],
  ['the machine cannot start it', ended({}), [{ ...mac, lacks: ['forge_sign_in'] }], null, [/alice-mac.*gh is not signed in/]],
  ['the run said nothing of what it was started with', ended(null, null), [mac], mac, [/did not say/]],
];

for (const [when, run, machines, on, words] of GONE) {
  test(`the form of a run like another says so when ${when}`, () => {
    const gone = goneFrom(run, offer(machines), on);
    assert.equal(gone.length, words.length, gone.join(' '));
    words.forEach((expected, at) => assert.match(gone[at] ?? '', expected));
  });
}

const copied = { ...AT_BASE, isCopied: true };
const fromPull = /** @type {const} */ ({ ...copied, kind: 'pull', typed: '12' });
const fromRun = /** @type {const} */ ({ ...copied, kind: 'run', run: RUN });

/** What the machine found under what was typed. @param {string | null} whyNot */
const found = (whyNot) => ({ ...NOT_ASKED, one: { ...NOT_ASKED.one, sought: '12', standing: /** @type {const} */ ('told'), pulls: [offeredPull({ whyNot })] } });

test('a place that another run began from and none can begin from now gives way to the base, and is named', () => {
  assert.deepEqual(settledPoint(fromPull, NOT_ASKED, mac), { point: fromPull, gone: null }, 'the machine did not answer yet');
  assert.deepEqual(settledPoint(fromPull, found(null), mac), { point: fromPull, gone: null });
  const closed = settledPoint(fromPull, found('It was closed.'), mac);
  assert.deepEqual(closed.point, AT_BASE);
  assert.match(closed.gone ?? '', /#12.*It was closed\./);
  assert.equal(settledPoint({ ...fromPull, isCopied: false }, found('It was closed.'), mac).gone, null, 'what the person typed stays, and says why it cannot be');

  assert.equal(settledPoint(fromRun, toldOf({ runs: [offeredRun()] }), mac).gone, null);
  const removed = settledPoint(fromRun, toldOf({ pulls: listed([]) }), mac);
  assert.deepEqual(removed.point, AT_BASE);
  assert.match(removed.gone ?? '', new RegExp(RUN));

  const older = settledPoint(fromPull, NOT_ASKED, machine());
  assert.deepEqual(older.point, AT_BASE);
  assert.match(older.gone ?? '', /too old/);
});
