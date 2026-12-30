import assert from 'node:assert/strict';
import { test } from 'node:test';

import { filledWith } from '../src/kanban-filled.js';
import {
  AT_BASE, NOT_ASKED, goesOnIn, listNote, lookAfter, markOf, moreOf, namesPull, parseStarts, pointEntries, pointRows, pointStops, pullAt, runNote,
  secondOf, startSent,
} from '../src/kanban-start-point.js';
import { ContractError } from '../src/shape.js';
import { RUN, machine } from './kanban-sample.js';
import { HEAD, answered, listed, offeredPull, offeredRun, toldOf } from './kanban-starts-sample.js';

/** @typedef {import('../src/kanban-start-point.js').Point} Point */
/** @typedef {import('../src/kanban-start-point.js').OfferedPull} OfferedPull */

const mac = machine({ beginsFrom: true });
const own = offeredPull({ isOwn: true });
const bobs = offeredPull({ author: 'bob' });
const fork = offeredPull({ author: 'bob', isFork: true });

/** A pull request that is picked in the list, and what the person agreed to for it. @param {OfferedPull} pull @param {boolean} [agrees] @returns {Point} */
const at = (pull, agrees = false) => ({ ...AT_BASE, kind: 'pull', pull, agreed: agrees ? markOf(pull) : null });

test('what a machine says a run can begin from is read, and another shape is refused where it differs', () => {
  const pull = { number: 12, title: 'Round the bill', author: null, branch: 'bob/round', base: 'main', head: HEAD, is_own: false, is_draft: true, is_fork: true, why_not: 'It was closed.' };
  const starts = {
    pulls: { listed: { pulls: [pull], rest: 'more' } }, branches: ['main'], all_branches: false,
    runs: [{ run: RUN, item: 42, branch: 'alice/42-round', pull: 'acme/widgets#7' }, { run: 'r-ba9876543210', item: 43, branch: 'alice/43-tax' }], all_runs: true,
  };
  assert.equal(parseStarts({ answer: null }), null);
  assert.deepEqual(parseStarts({ answer: { starts } }), {
    pulls: {
      pulls: [offeredPull({ title: 'Round the bill', author: null, isDraft: true, isFork: true, whyNot: 'It was closed.' })], rest: 'more', why: null,
    },
    branches: ['main'],
    allBranches: false,
    runs: [{ run: RUN, item: 42, branch: 'alice/42-round', pull: 'acme/widgets#7' }, { run: 'r-ba9876543210', item: 43, branch: 'alice/43-tax', pull: null }],
    allRuns: true,
  });
  assert.equal(parseStarts({ answer: { starts: { ...starts, pulls: { unread: { why: 'gh is not signed in' } } } } })?.pulls.why, 'gh is not signed in');
  /** @type {[object, string][]} */
  const broken = [
    [{ pulls: { listed: { pulls: [{ ...pull, is_fork: undefined }], rest: 'more' } } }, '$.answer.starts.pulls.listed.pulls[0].is_fork'],
    [{ pulls: { listed: { pulls: [], rest: 'some' } } }, '$.answer.starts.pulls.listed.rest'],
    [{ pulls: { hidden: {} } }, '$.answer.starts.pulls'],
  ];
  for (const [over, path] of broken) {
    assert.throws(() => parseStarts({ answer: { starts: { ...starts, ...over } } }), (error) => error instanceof ContractError && error.path === path, path);
  }
});

/** @type {[string, boolean][]} */
const TYPED = [
  ['12', true],
  ['#12', true],
  ['acme/widgets#12', true],
  ['https://github.com/acme/widgets/pull/12', true],
  ['github.com/acme/widgets/pull/12/files?w=1#diff', true],
  ['0', false],
  ['round', false],
  ['acme/widgets', false],
  ['https://github.com/acme/widgets/issues/12', false],
  ['https://git.example.com/acme/widgets/pull/12', false],
];

for (const [typed, isOne] of TYPED) {
  test(`“${typed}” ${isOne ? 'names' : 'does not name'} a pull request`, () => {
    assert.equal(namesPull(typed), isOne);
  });
}

/** What the form of a start sends of where it begins. @param {Point} point @param {import('../src/kanban-start-point.js').StartsKnown} [starts] */
const sent = (point, starts = toldOf({})) => startSent(filledWith(pointEntries(point, starts)));

/** @type {[string, Point, Record<string, unknown>][]} */
const SENT = [
  ['the base sends nothing of it', { ...at(bobs), kind: 'base' }, {}],
  ['their own pull request is gone on in, and nothing had to be agreed to', at(own), { way: 'go_on', agreed: { their_branch: false, fork_code: false } }],
  ['a pull request of another member is worked beside', at(bobs), { way: 'beside', agreed: { their_branch: false, fork_code: false } }],
  ['with their word the run pushes to the branch of another member', at(bobs, true), { way: 'go_on', agreed: { their_branch: true, fork_code: false } }],
  ['a fork is only worked beside, with their word that its code runs', at(fork, true), { way: 'beside', agreed: { their_branch: false, fork_code: true } }],
  ['a fork of their own is no less a fork', at({ ...fork, isOwn: true }, true), { way: 'beside', agreed: { their_branch: false, fork_code: true } }],
];

for (const [what, point, expected] of SENT) {
  test(`a start: ${what}`, () => {
    assert.deepEqual(sent(point), Object.keys(expected).length === 0 ? {} : { from: { pull: { number: 12, head: HEAD, ...expected } } });
  });
}

test('a start from another run names it, and the name of the branch, how it opens and the base go only when they were chosen', () => {
  assert.deepEqual(sent({ ...AT_BASE, kind: 'run', run: RUN }, toldOf({ runs: [offeredRun()] })), { from: { run: RUN } });
  assert.deepEqual(startSent(filledWith([['base', 'release/2'], ['branch', 'alice/round'], ['opens', 'draft']])), { base: 'release/2', branch: 'alice/round', opens: 'draft' });
  assert.deepEqual(startSent(filledWith([['base', ''], ['branch', ' '], ['opens', '']])), {});
});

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

/** What a form says while the pull request typed into it stands so. @param {Partial<import('../src/kanban-start-point.js').Look>} one */
const looking = (one) => pointStops(typed, { ...NOT_ASKED, one: { ...NOT_ASKED.one, sought: '12', ...one } }, mac);

/** @type {[string, string | null, RegExp][]} */
const STOPS = [
  ['no pull request is chosen', pointStops({ ...AT_BASE, kind: 'pull' }, toldOf({}), mac), /^Choose a pull request/],
  ['what is typed names none', pointStops({ ...typed, typed: 'round' }, toldOf({}), mac), /^Write the number/],
  ['the machine looks for the one that was typed', looking({ standing: 'asking' }), /is not read yet/],
  ['the machine did not find the one that was typed', looking({ standing: 'failed', why: 'gh is not signed in' }), /is not read yet/],
  ['the answer is about what was typed before', looking({ sought: '1', standing: 'told', pulls: [offeredPull({ number: 1 })] }), /is not read yet/],
  ['no run begins from the one that was typed', looking({ standing: 'told', pulls: [offeredPull({ whyNot: 'It was closed.' })] }), /#12.*It was closed\./],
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

test('the pull request a run goes on in is known once it is read, and until then by the number typed', () => {
  assert.equal(goesOnIn(at(own), toldOf({})), 12);
  assert.equal(goesOnIn(at(bobs), toldOf({})), null);
  assert.equal(goesOnIn(typed, NOT_ASKED), 12);
  assert.equal(goesOnIn({ ...typed, typed: 'https://github.com/acme/widgets/pull/12' }, NOT_ASKED), null);
  assert.equal(goesOnIn(AT_BASE, NOT_ASKED), null);
});

test('the list says that it is not whole, and an empty one says no more than is known', () => {
  const note = (/** @type {Partial<import('../src/kanban-start-point.js').Look>} */ over) => listNote({ ...NOT_ASKED.list, standing: 'told', ...over });
  assert.equal(note({ pulls: [own] }), null);
  assert.match(note({ pulls: [own, bobs], rest: 'more' }) ?? '', /^Only the 2 .*are here/);
  assert.match(note({ pulls: [own], rest: 'not_looked_at' }) ?? '', /^Not every open pull request was looked at/);
  assert.equal(note({}), 'No pull request is open.');
  assert.equal(note({ sought: 'round' }), 'No open pull request fits.');
  assert.match(note({ sought: 'round', rest: 'not_looked_at' }) ?? '', /not every one was looked at/);
});

test('of a run with a pull request it is said what its work lacks and what a merge into its branch does not do', () => {
  assert.match(runNote(offeredRun({ pull: 'acme/widgets#7' })), /did not publish is not in it.*does not complete the item/);
  assert.match(runNote(offeredRun()), /last commit/);
});

test('what came of a question is told in words, and what the machine said beside a forge that did not answer is kept', () => {
  const after = (/** @type {Parameters<typeof lookAfter>[0]} */ heard) => lookAfter(heard, { of: 'list', sought: 'round', host: 'alice-mac' });
  assert.deepEqual(after(answered({ pulls: listed([own], 'more') })).look, { sought: 'round', standing: 'told', why: null, pulls: [own], rest: 'more' });
  const refused = after(answered({ pulls: { pulls: [], rest: 'nothing', why: 'gh is not signed in' }, branches: ['main'] }));
  assert.deepEqual([refused.look.standing, refused.look.why, refused.told?.branches], ['failed', 'gh is not signed in', ['main']]);
  assert.equal(after({ kind: 'silent' }).look.why, 'alice-mac did not answer.');
  assert.match(after({ kind: 'failed' }).look.why ?? '', /could not be reached/);
  assert.equal(after({ kind: 'refused', code: 'nobody_listens', message: 'alice-mac does not listen', details: {} }).look.why, 'alice-mac does not listen');
});

test('one pull request is found only when the answer is that one', () => {
  const found = (/** @type {readonly OfferedPull[]} */ pulls) => {
    const { look } = lookAfter(answered({ pulls: listed(pulls) }), { of: 'one', sought: '12', host: 'alice-mac' });
    return [look.standing, pullAt(typed, { ...NOT_ASKED, one: look })?.number ?? null];
  };
  assert.deepEqual(found([own]), ['told', 12]);
  assert.deepEqual(found([]), ['failed', null]);
  assert.deepEqual(found([own, bobs]), ['failed', null]);
});
