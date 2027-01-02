// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { placesOf } from '../src/candidate-places.js';
import { proposalsOf, rowsOf } from '../src/candidate-rows.js';
import { stepsOf } from '../src/candidate-steps.js';
import { verdictOf } from '../src/candidate-verdict.js';
import { C, PLACE, broken, candidateOf, here, kept, process, report } from './candidate-sample.js';
import { machine } from './kanban-sample.js';

/** @typedef {import('../src/candidate-rows.js').Ask} Ask */
/** @typedef {import('../src/candidate-answers.js').Here} Here */

/**
 * The rows of bob-mac.
 * @param {Partial<Here>} there
 * @param {Partial<Omit<Parameters<typeof rowsOf>[0], 'here' | 'host'>>} [over]
 */
const rows = (there, over = {}) => rowsOf({ here: here(there), host: 'bob-mac', proposals: new Map(), asks: [], isPutAway: () => false, reports: new Map(), ...over });

/** What stands in each row: its title, its state, and the button that comes first once its report is there. @param {ReturnType<typeof rows>} shown */
const told = (shown) => shown.map((row) => [row.title, row.state.words, stepsOf(row, report()).primary?.words ?? null]);

/** What each row says beside its state. @param {ReturnType<typeof rows>} shown */
const said = (shown) => shown.flatMap(({ notes }) => notes.map(({ lead, words }) => [lead, words]));

/** @param {string} code @param {string} words @returns {import('../src/candidate-answers.js').ProcessState} */
const refused = (code, words) => ({ kind: 'refused', said: { code, words } });

/** What this page asked for. @param {Partial<Ask>} [over] @returns {Ask} */
const asked = (over = {}) => ({
  id: 'propose asked-1', want: { do: 'propose', key: 'asked-1', candidate: C }, of: C, scenario: 'release', standing: 'sending', why: null, isOfNames: false, isSettled: false, ...over,
});

test('each standing of a candidate has its words, and the step that it calls for comes first', () => {
  const title = 'release for production';
  for (const [standing, words, primary] of /** @type {const} */ ([
    ['checking', 'Checking, 3 of 25 trials', 'Stop the check'],
    ['open', 'Not checked to the end', 'Go on'],
    ['passed', 'Passed', 'Propose it'],
    ['no_answer', 'No answer', 'Go on'],
    ['unsteady', 'Not steady', 'Check again'],
    ['base_fails', 'The base fails', 'Check again'],
    ['broken', '2 changes break it', 'Check without totals'],
  ])) {
    const shown = rows({ kept: [kept({ standing })], processes: standing === 'checking' ? [process()] : [] }, { reports: new Map([[C, report()]]) });
    assert.deepEqual(told(shown), [[title, words, primary]], standing);
  }
  assert.deepEqual(told(rows({ kept: [kept({ mayBeProposed: false })] })), [[title, 'Passed', null]]);
});

test('what was begun for a candidate and how it ended stands in its row', () => {
  const unknown = 'Nobody knows what came of it: its process is gone.';
  for (const [kind, state, standing, words, primary, says] of /** @type {const} */ ([
    ['propose', { kind: 'runs' }, 'passed', 'Being proposed', null, []],
    ['tell', { kind: 'runs' }, 'broken', 'Telling its items', null, []],
    ['remove', { kind: 'runs' }, 'passed', 'Being removed', null, []],
    ['publish', { kind: 'runs' }, 'passed', 'Being published', null, []],
    ['tell', { kind: 'done' }, 'passed', 'Passed', 'Propose it', [['Its items were told.', null]]],
    ['remove', refused('held', 'It is in use.'), 'passed', 'Passed', 'Propose it', [['It was not removed:', 'It is in use.']]],
    ['again', refused('stopped', 'Stopped.'), 'open', 'Stopped', 'Go on', []],
    ['again', { kind: 'unsure', said: null }, 'open', 'Not checked to the end', 'Go on', [[unknown, null]]],
    ['propose', { kind: 'unsure', said: { code: 'unreachable', words: 'No answer came.' } }, 'passed', 'Passed', 'Propose it', [['Nobody knows what came of it:', 'No answer came.']]],
  ])) {
    const shown = rows({ kept: [kept({ standing })], processes: [process({ kind, state }), process({ key: 'older', kind: 'check', state: refused('broken_off', 'An older one.') })] });
    assert.deepEqual([told(shown), said(shown)], [[['release for production', words, primary]], says], `${kind} ${state.kind}`);
  }
});

test('what a command of the terminal needs for itself is not offered until its end, and the rest is', () => {
  const offered = (/** @type {Partial<Here>} */ there) => rows({ isBusyInTerminal: true, ...there }).map((row) => {
    const { primary, others } = stepsOf(row, report({ mayGoOn: true }));
    return [row.state.words, ...[primary, ...others].flatMap((step) => step?.words ?? [])];
  });
  assert.deepEqual(offered({ kept: [kept({ standing: 'checking' })] }), [['Checking in the terminal']]);
  assert.deepEqual(offered({ kept: [kept()] }), [['Passed', 'Propose it', 'Tell the items']]);
  assert.deepEqual(offered({ kept: [{ kind: 'unreadable', candidate: C, why: 'It cannot be read.' }] }), [['Cannot be read']]);
});

test('a candidate that somebody has to decide on stands on the page once, and one that closed unpublished stands with its machine again', () => {
  const offered = (/** @type {readonly import('../src/candidate-rows.js').ProposalStands[]} */ ...places) => told(rows({ kept: [kept()] }, { proposals: proposalsOf(places.map((place) => ({ candidate: C, place }))) }));
  const back = [['release for production', 'Passed', 'Propose it']];
  assert.deepEqual([offered('open'), offered('published'), offered('closed')], [[], [], back]);
  assert.deepEqual([offered('closed', 'open'), offered('closed', 'published')], [[], []]);
});

test('a candidate that is checked anew while it is proposed or published has a row until that end was told, and is not offered again there', () => {
  const title = 'release for production';
  const shown = (/** @type {import('../src/candidate-rows.js').ProposalStands} */ place, /** @type {Partial<import('../src/candidate-answers.js').Process>} */ over, isPutAway = () => false) => {
    const all = rows({ kept: [kept()], processes: [process(over)] }, { proposals: new Map([[C, place]]), isPutAway });
    return [told(all), said(all)];
  };
  const state = refused('broken_off', 'It was broken off.');
  assert.deepEqual(shown('open', {}), [[[title, 'Checking, 3 of 25 trials', 'Stop the check']], []]);
  assert.deepEqual(shown('open', { state }), [[[title, 'Proposed', null]], [['It was not checked:', 'It was broken off.']]]);
  assert.deepEqual(shown('published', { state })[0], [[title, 'Published', null]]);
  for (const nothing of [shown('open', { state }, () => true), shown('open', { state: { kind: 'done' } }), shown('open', { kind: 'publish', state })]) {
    assert.deepEqual(nothing, [[], []]);
  }
});

test('a check that was to go on and is of another candidate says so', () => {
  const words = 'The base or a change moved meanwhile, so this is another candidate, and it is checked from the beginning.';
  const goesOn = (/** @type {string} */ candidate, /** @type {import('../src/candidate-rows.js').How} */ how) => said(rows(
    { kept: [kept()], processes: [process({ key: 'asked-1', kind: 'again' })] },
    { asks: [asked({ want: { do: 'again', key: 'asked-1', candidate, how }, of: candidate, standing: 'began', isSettled: true })] },
  ));
  assert.deepEqual([goesOn(candidateOf('9'), 'go_on'), goesOn(C, 'go_on'), goesOn(candidateOf('9'), { without: [0] })], [[[words, null]], [], []]);
});

test('a candidate that was just proposed is not offered again before the page shows its proposal', () => {
  const done = { kept: [kept()], processes: [process({ key: 'asked-1', kind: 'propose', state: { kind: 'done' } })] };
  const title = 'release for production';
  assert.deepEqual(told(rows(done, { asks: [asked({ standing: 'began', isSettled: true })] })), [[title, 'Proposed', null]]);
  assert.deepEqual(told(rows(done)), [[title, 'Passed', 'Propose it']]);
});

test('a check whose changes are put together still has a row of its own, and so has one whose candidate is not kept, unless it was removed after', () => {
  const ask = asked({ id: 'check check-1', want: { do: 'check', key: 'check-1', scenario: 'release', changes: 'listed' }, of: null, standing: 'began', isSettled: true });
  const processes = [process({ candidate: null })];
  assert.deepEqual(told(rows({ kept: [kept()], processes }, { asks: [ask] })), [
    ['Putting the changes of release together', 'At work', 'Stop the check'],
    ['release for production', 'Passed', 'Propose it'],
  ]);
  const gone = process({ key: 'gone', candidate: candidateOf('9'), state: refused('broken_off', 'It was broken off.') });
  const removal = (/** @type {string} */ at) => process({ key: 'removal', kind: 'remove', candidate: candidateOf('9'), beganAt: new Date(at), state: { kind: 'done' } });
  const [before, after] = [removal('2026-03-02T09:10:00Z'), removal('2026-03-02T09:30:00Z')];
  assert.deepEqual(told(rows({ processes: [process({ key: 'gone', candidate: candidateOf('9') })] })), [['Putting changes together', 'At work', 'Stop the check']]);
  assert.deepEqual([said(rows({ processes: [gone, before] })), told(rows({ processes: [after, gone] }))], [[['It was not checked:', 'It was broken off.']], []]);
});

test('a check whose candidate is not told has no row while others are kept too, unless it is at work or was asked for here', () => {
  const gone = process({ key: 'gone', candidate: candidateOf('9'), state: refused('stopped', 'It was stopped.') });
  const ask = asked({ id: 'check gone', want: { do: 'check', key: 'gone', scenario: 'release', changes: 'listed' }, of: null, standing: 'began', isSettled: true });
  const shown = (/** @type {Partial<Here>} */ there, /** @type {Parameters<typeof rows>[1]} */ over = {}) => told(rows({ processes: [gone], hasMore: true, ...there }, over)).length;
  assert.deepEqual([shown({}), shown({ hasMore: false }), shown({ processes: [process({ candidate: candidateOf('9') })] }), shown({}, { asks: [ask] })], [0, 1, 1, 1]);
  const why = (/** @type {boolean} */ hasMore) => said(rows({ processes: [gone], hasMore }, { asks: [ask] }));
  assert.deepEqual([why(false), why(true)], [[['It was stopped, and nothing is kept of it.', null]], [['It was stopped.', null]]]);
});

test('a check that was asked to stop before its candidate was known says so in the row of the candidate', () => {
  const stop = asked({ id: 'stop check-1', want: { do: 'stop', key: 'check-1' }, of: 'check-1', standing: 'began' });
  const shown = (/** @type {Ask} */ ask) => rows({ kept: [kept({ standing: 'checking' })], processes: [process()] }, { asks: [ask] });
  assert.deepEqual(shown(stop).map(({ state }) => state.words), ['Stopping the check']);
  assert.deepEqual(said(shown({ ...stop, standing: 'silent' })), [['It is not known whether bob-mac ends it.', null]]);
});

test('a refusal is put away by what was asked, and how something ended by its process', () => {
  const stop = asked({ id: 'stop check-1', want: { do: 'stop', key: 'check-1' }, standing: 'refused', why: 'It cannot be.' });
  const [row] = rows({ kept: [kept()], processes: [process({ state: refused('broken_off', 'It was broken off.') })] }, { asks: [stop] });
  assert.deepEqual(row?.notes.map(({ putsAway, drops }) => [putsAway, drops]), [['check-1', null], [null, 'stop check-1']]);
});

test('a check that was refused before there was a candidate stays until it is put away or a later one of its scenario succeeds', () => {
  const first = process({ key: 'first', candidate: null, state: refused('conflict', 'taxes is no branch.') });
  const later = process({ key: 'later', beganAt: new Date('2026-03-02T09:30:00Z'), state: { kind: 'done' } });
  const ask = (/** @type {string} */ scenario) => asked({ id: 'check first', want: { do: 'check', key: 'first', scenario, changes: 'listed' }, of: null, scenario, standing: 'began', isSettled: true });
  const shown = (/** @type {Partial<Here>} */ there, /** @type {Parameters<typeof rows>[1]} */ over) => {
    const all = rows(there, over);
    return [told(all).map(([title, words]) => [title, words]), said(all)];
  };
  const stays = [[['The check of release', 'Not begun']], [['Nothing was checked:', 'taxes is no branch.']]];
  const passed = [['release for production', 'Passed']];
  assert.deepEqual(shown({ processes: [first] }, { asks: [ask('release')] }), stays);
  assert.deepEqual(shown({ processes: [first] }, { asks: [ask('release')], isPutAway: (key) => key === 'first' }), [[], []]);
  assert.deepEqual(shown({ kept: [kept()], processes: [later, first] }, { asks: [ask('release')] }), [passed, []]);
  assert.deepEqual(shown({ kept: [kept()], processes: [later, first] }, { asks: [ask('nightly')] })[0], [['The check of nightly', 'Not begun'], ...passed]);
  assert.deepEqual(shown({ kept: [kept()], processes: [first, { ...later, beganAt: new Date('2026-03-02T09:10:00Z') }] }, { asks: [ask('release')] })[0], [['The check of release', 'Not begun'], ...passed]);
});

test('what this page asked for is said in its row, and while the machine has not answered nothing else is offered there', () => {
  for (const [over, lead, words, isAsked, canRepeat] of /** @type {const} */ ([
    [{}, 'Asking bob-mac…', null, true, false],
    [{ standing: 'silent' }, 'It is not known whether bob-mac began it.', null, false, true],
    [{ standing: 'refused', why: 'It was checked anew.' }, 'It was checked anew.', null, false, false],
  ])) {
    const [row] = rows({ kept: [kept()] }, { asks: [asked(over)] });
    assert.deepEqual([row?.notes.map((note) => [note.lead, note.words, note.repeats !== null]), row?.isAsked], [[[lead, words, canRepeat]], isAsked]);
  }
});

test('two checkouts of one place are one, and two clones stand apart with a number where they read alike', () => {
  const [one, other, clone, studio] = [
    machine({ listener: 'a', repository: 'widgets' }),
    machine({ listener: 'b', repository: 'widgets' }),
    machine({ listener: 'c', repository: 'widgets' }),
    machine({ listener: 'd', repository: 'widgets', id: 'studio', host: 'alice-studio' }),
  ];
  const at = new Map([['a', PLACE], ['b', PLACE], ['c', 'f'.repeat(24)], ['d', PLACE]]);
  const places = placesOf([one, other, clone, studio], (listener) => at.get(listener) ?? null);
  assert.deepEqual(places.map(({ label, checkouts }) => [label, checkouts.map(({ listener }) => listener)]), [
    ['alice-mac · widgets · 1', ['a', 'b']],
    ['alice-mac · widgets · 2', ['c']],
    ['alice-studio · widgets', ['d']],
  ]);
});

test('the report says first who breaks the check, and then what of that is not proven', () => {
  const words = (/** @type {Parameters<typeof broken>[0]} */ found) => {
    const { first, more } = verdictOf(report({ verdict: broken(found) }), 'broken');
    return [first, ...more];
  };
  const more = 'Other changes may cause the same failure too.';
  const compared = 'Which check fails was compared, and not why.';
  const conflict = /** @type {const} */ ({ kind: 'conflict', change: 1 });
  for (const [found, says] of /** @type {[Parameters<typeof broken>[0], string[]][]} */ ([
    [{}, ['totals and taxes break test together. Without either one it passes.', more, compared]],
    [{ changes: [0, 1, 2] }, ['totals, taxes and rates break test together. Without any one of them it passes.', more, compared]],
    [{ changes: [1] }, ['taxes breaks test by itself.', more, compared]],
    [{ needed: [0] }, ['totals and taxes break test together. Without taxes it passes.', more, 'Another of them cannot be joined without totals, so it was not tried so.', compared]],
    [{ failure: conflict }, ['totals and taxes do not join each other. Without either one the rest joins.', more]],
    [{ failure: conflict, needed: [0] }, ['taxes does not join the base with totals, which it needs.', more]],
    [
      { comesBack: false, unproven: { first: [{ without: [0], trial: null }, { without: [1], trial: 4 }], more: 2 }, stopped: 'trials' },
      [
        'totals and taxes break test together. Whether it takes all of them is not known.',
        'Without totals: not tried.',
        'Without taxes: trial 4 does not tell.',
        '2 more are not proven.',
        'The failure was not seen once more on just these changes.',
        'It was looked for no further: the trials were used up.',
        compared,
      ],
    ],
  ])) {
    assert.deepEqual(words(found), says);
  }
});
