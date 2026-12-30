import assert from 'node:assert/strict';
import { test } from 'node:test';

import { againPicked, goneFrom, likePicked, openedWith, pullPicked, settleLike, settledPoint } from '../src/kanban-start-like.js';
import { AT_BASE } from '../src/kanban-start-point.js';
import { UNCHOSEN, startOffer } from '../src/kanban-start.js';
import { NOT_ASKED } from '../src/kanban-starts.js';
import { RUN, card, item, itemRun, known, machine, order, pair, pullOf } from './kanban-sample.js';
import { listed, offeredPull, offeredRun, toldOf } from './kanban-starts-sample.js';

/** @typedef {import('../src/kanban-began.js').Began} Began */

const mac = machine({ beginsFrom: true, agents: [pair(null), pair('quick')], pipelines: [{ name: 'plan', title: 'A plan first', why: null }] });
const studio = machine({ listener: 'a11ce001a11ce001a11ce001a11ce001', id: '00000000000000000000000000000a12', host: 'alice-studio' });

/** @param {readonly import('../src/kanban-control.js').Machine[]} machines */
const offer = (machines) => startOffer({
  control: known(machines), card: card(), brief: { status: 'shown', item: item() }, board: { me: 'alice', taken: [] }, added: [], goesOnIn: null,
});

/** A run that was over, started with these. @param {Partial<Began> | null} began @param {string | null} [pipeline] */
const ended = (began, pipeline = 'plan') => itemRun({ began: began === null ? null : { base: null, profile: null, from: null, ...began }, pipeline });

/**
 * What the form opens with for another run like this one.
 * @param {import('../src/kanban-item.js').Run} run
 * @param {readonly import('../src/kanban-pulls.js').Pull[]} [pulls] the pull requests of the item
 * @param {readonly import('../src/kanban-control.js').Machine[]} [machines] those that listen
 */
const openedLike = (run, pulls = [], machines = [mac]) => openedWith(likePicked(RUN), { item: item({ runs: [run] }), card: card({ pulls }), control: known(machines) });

/** What the form opens with where nothing was started before. @param {string} pick */
const openedAt = (pick) => openedWith(pick, { item: item(), card: card(), control: known([mac]) });

/** What of a run the form goes by. @param {import('../src/kanban-item.js').Run} run */
const like = (run) => openedLike(run).earlier;

const NOTHING_SAID = { base: '', branch: '', opens: '' };

test('a form opened for a run like another stands where that one began, and one opened for a pull request at that', () => {
  assert.deepEqual(openedLike(ended({ base: 'release/2' })).more, { ...NOTHING_SAID, base: 'release/2' });
  assert.deepEqual(openedLike(ended({ from: { kind: 'run', run: RUN } })).point, { ...AT_BASE, kind: 'run', run: RUN, isCopied: true });
  assert.deepEqual(openedAt(pullPicked('acme/web#14')), {
    earlier: null, note: null, more: NOTHING_SAID, point: { ...AT_BASE, kind: 'pull', typed: 'acme/web#14' },
  });
  assert.deepEqual(openedAt(''), { earlier: null, note: null, more: NOTHING_SAID, point: AT_BASE });
});

test('the pull request that another run began from is named in full where it is known in which repository, and by its number elsewhere', () => {
  const run = ended({ from: { kind: 'pull', number: 14, way: 'go_on' } });
  const web = pullOf('acme/web#14', { repositoryId: 'web' });
  const pulls = [web, pullOf('acme/api#114'), pullOf('acme/api#14')];
  assert.deepEqual(openedLike(run, pulls).point, { ...AT_BASE, kind: 'pull', typed: 'acme/api#14', isCopied: true });
  const typed = (/** @type {Parameters<typeof openedLike>} */ ...of) => openedLike(...of).point.typed;
  assert.equal(typed(run, [web]), '14', 'one of another repository is another one');
  assert.equal(typed(run, [pullOf('acme/api#14', { repositoryId: null })]), '14', 'nobody said in which it is');
  assert.equal(typed(run, pulls, [studio]), '14', 'its machine does not listen');
  assert.equal(typed(run, pulls, [mac, { ...mac, listener: studio.listener, repository: 'web' }]), '14', 'its machine listens in two');
});

/** A start of alice's that was refused, and what it asked for. @param {Partial<import('../src/kanban-began.js').Asked> | null} asked */
const refused = (asked) => order({
  listener: mac.listener, standing: 'refused', asked: asked === null ? null : { base: null, profile: null, pipeline: null, from: null, branch: null, opens: null, ...asked },
});

/** What the form opens with to ask for that start again. @param {ReturnType<typeof refused>} one */
const openedAgain = (one) => openedWith(againPicked(one.id), { item: item(), card: card(), control: known([mac], [order({ id: 9 }), one]) });

test('a form opened to ask for a start again has all that was asked for', () => {
  const opened = openedAgain(refused({
    base: 'main', profile: 'quick', pipeline: 'plan', from: { kind: 'pull', number: 12, way: 'go_on' }, branch: 'alice/round', opens: 'draft',
  }));
  assert.deepEqual(opened.point, { ...AT_BASE, kind: 'pull', typed: '12', isCopied: true }, 'nothing is agreed to');
  assert.deepEqual(opened.more, { base: 'main', branch: 'alice/round', opens: 'draft' });
  assert.equal(opened.note, null);
  const sibling = { ...mac, listener: studio.listener };
  assert.deepEqual(settleLike(UNCHOSEN, offer([sibling, mac]), opened.earlier), { who: 'agents', machine: mac, profile: 'quick', pipeline: 'plan' });
  assert.deepEqual(goneFrom(opened.earlier, offer([sibling]), sibling), ['The earlier one was for a checkout on alice-mac that does not listen now.']);
});

test('a form opened to ask for a start again says that its place is not known only when the server did not tell what was asked for', () => {
  const untold = openedAgain(refused(null));
  assert.deepEqual([untold.earlier, untold.point, untold.more], [null, AT_BASE, NOTHING_SAID]);
  assert.equal(untold.note, 'The place the earlier start was to begin from is not known here. Choose it again.');
  const fromBase = openedAgain(refused({}));
  assert.deepEqual([fromBase.note, fromBase.point], [null, AT_BASE]);
});

test('a run like another gets its machine, its agents and its pipeline', () => {
  const quick = like(ended({ profile: 'quick' }));
  const chosen = settleLike(UNCHOSEN, offer([studio, mac]), quick);
  assert.deepEqual(chosen, { who: 'agents', machine: mac, profile: 'quick', pipeline: 'plan' });
  const later = { ...chosen, profile: null };
  assert.deepEqual(settleLike(later, offer([studio, mac]), quick), later, 'what the person chose since stands');
  assert.deepEqual(settleLike(UNCHOSEN, offer([studio, mac]), like(ended({}, null))).pipeline, null);
});

test('what is gone from the machine gives way to what it is set to', () => {
  const old = machine({ agents: [pair(null), { profile: 'quick', does: null, reviews: null, unreviewed: null, why: 'None is installed.' }] });
  assert.deepEqual(settleLike(UNCHOSEN, offer([old]), like(ended({ profile: 'quick' }))), { who: 'agents', machine: old, profile: null, pipeline: null });
});

/** @type {[string, ReturnType<typeof ended>, readonly import('../src/kanban-control.js').Machine[], import('../src/kanban-control.js').Machine | null, readonly RegExp[]][]} */
const GONE = [
  ['nothing is gone', ended({ profile: 'quick' }), [mac], mac, []],
  ['the profile is gone', ended({ profile: 'slow' }), [mac], mac, [/profile slow/]],
  ['the pipeline is gone', ended({}, 'bug'), [mac], mac, [/pipeline bug/]],
  ['the machine does not listen', ended({}), [studio], null, [/on alice-mac that does not listen now/]],
  ['the machine cannot start it', ended({}), [{ ...mac, lacks: ['forge_sign_in'] }], null, [/alice-mac.*gh is not signed in/]],
  ['the run said nothing of what it was started with', ended(null, null), [mac], mac, [/did not say/]],
];

for (const [when, run, machines, on, words] of GONE) {
  test(`the form of a run like another says so when ${when}`, () => {
    const gone = goneFrom(like(run), offer(machines), on);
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
  const closed = settledPoint(fromPull, found('No branch is named bob/\u202Edeen.'), mac);
  assert.deepEqual(closed.point, AT_BASE);
  assert.match(closed.gone ?? '', /#12.*bob\/\[U\+202E\]deen\./);
  assert.equal(settledPoint({ ...fromPull, isCopied: false }, found('It was closed.'), mac).gone, null, 'what the person typed stays, and says why it cannot be');

  assert.equal(settledPoint(fromRun, toldOf({ runs: [offeredRun()] }), mac).gone, null);
  const removed = settledPoint(fromRun, toldOf({ pulls: listed([]) }), mac);
  assert.deepEqual(removed.point, AT_BASE);
  assert.equal(removed.gone, `The earlier one was to begin from the work of ${RUN}, which alice-mac does not offer now.`);
  assert.equal(
    settledPoint(fromRun, toldOf({ allRuns: false }), mac).gone,
    `The earlier one was to begin from the work of ${RUN}, which is not among the runs alice-mac named. Only its latest are named.`,
  );

  const older = settledPoint(fromPull, NOT_ASKED, machine());
  assert.deepEqual(older.point, AT_BASE);
  assert.match(older.gone ?? '', /^The earlier one was not to begin from the base branch\. .*too old/);
});
