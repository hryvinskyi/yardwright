// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import {
  asksNothing, formOf, isShown, linesOf, placeOf, stopOf, unmetOf, wantedOf, withCheck, withCheckWords, withCommand, withTick,
} from '../src/machine-project-form.js';
import { movedTo } from '../src/machine-project-moved.js';
import { open, proposed, standing, there } from './machine-project-sample.js';

/** @typedef {import('../src/machine-project-form.js').ProjectForm} ProjectForm */
/** @typedef {import('../src/machine-project-form.js').Typed} Typed */

/** A form of a project into which something was typed. @param {object} over @param {readonly ((typed: Typed) => Typed)[]} changes @returns {ProjectForm} */
const filled = (over, ...changes) => {
  const form = formOf(standing(over));
  return { ...form, typed: changes.reduce((typed, change) => change(typed), form.typed) };
};

const TEST = 'check:.:npm:test';

/** What a person says of a proposal of `npm test`, or of another one when no command is written. @param {string} id @param {{ isTaken?: boolean, text?: string }} words @returns {(typed: Typed) => Typed} */
const says = (id, { isTaken, text }) => (typed) => {
  const ticked = isTaken === undefined ? typed : withTick(typed, id, isTaken);
  return text === undefined ? ticked : withCommand(ticked, { id, commands: [{ text: 'npm test', missing: null }] }, text);
};

/** An own check, the first of the form. @param {string} name @param {string} text @returns {(typed: Typed) => Typed} */
const adds = (name, text) => (typed) => {
  const next = withCheck(typed);
  return withCheckWords(next, next.checks.at(-1)?.key ?? '', { name, text });
};

const MARKED = proposed('test', 'npm test');
const FOUND = proposed('test', 'npm test', { is_marked: false });
const CHANGED = proposed('test', 'npm test', { stands: 'changed', now: 'npm run old' });
const YOURS = proposed('test', 'npm test', { stands: 'yours', now: 'make test', is_marked: false });
const LEFT_OUT = proposed('test', 'npm test', { stands: 'left_out', is_marked: false });
const OPEN = open('test', ['npm test', 'pnpm test']);

test('the machine is told of each proposal that is taken or typed, and of one that is left and would be proposed again', () => {
  for (const [what, proposal, change, wanted, line] of /** @type {const} */ ([
    ['one that is marked', MARKED, {}, 'take', { was: null, command: 'npm test' }],
    ['one that is marked and left', MARKED, { isTaken: false }, 'leave', null],
    ['one that is not marked', FOUND, {}, 'leave', null],
    ['one that the project changed, and that is left', CHANGED, { isTaken: false }, 'leave', null],
    ['one that was left before', LEFT_OUT, {}, undefined, null],
    ['one beside what the person wrote', YOURS, {}, 'leave', null],
    ['one that the person ticks', FOUND, { isTaken: true }, 'take', { was: null, command: 'npm test' }],
    ['one with a command of the person', MARKED, { text: 'npm test -- --ci' }, { set: 'npm test -- --ci' }, { was: null, command: 'npm test -- --ci' }],
    ['one that the project changed', CHANGED, {}, 'take', { was: 'npm run old', command: 'npm test' }],
    ['one that keeps what the settings run', CHANGED, { text: 'npm run old' }, { set: 'npm run old' }, null],
    ['one in place of what the person wrote', YOURS, { isTaken: true }, 'take', { was: 'make test', command: 'npm test' }],
    ['one of several commands', OPEN, { isTaken: true, text: 'pnpm test' }, { set: 'pnpm test' }, { was: null, command: 'pnpm test' }],
  ])) {
    const form = filled({ has_settings: true, proposals: [proposal] }, says(TEST, change));
    assert.deepEqual(wantedOf(form).proposals, wanted === undefined ? {} : { [TEST]: wanted }, what);
    assert.deepEqual(linesOf(form), line === null ? [] : [{ part: 'checks', name: 'test', ...line }], what);
    assert.equal(asksNothing(form), wanted === undefined, what);
  }
});

test('what the settings run already is not decided about, and a check of the person comes after those of the project', () => {
  const form = filled({ has_settings: true, proposals: [there('lint', 'npm run lint'), MARKED] }, adds('types', './check types'));
  assert.deepEqual(wantedOf(form), { proposals: { [TEST]: 'take' }, checks: [{ name: 'types', command: './check types' }] });
  assert.deepEqual(linesOf(form).map(({ name }) => name), ['test', 'types']);
});

test('a checkout without settings always asks, so that the machine says what they lack', () => {
  assert.equal(asksNothing(filled({ proposals: [] })), false);
  assert.equal(asksNothing(filled({ proposals: [], has_settings: true })), true);
  assert.equal(asksNothing(filled({ proposals: [], has_settings: true }, withCheck)), false);
});

test('what the machine would refuse is found before it is asked, where it is typed', () => {
  for (const [what, change, stop] of /** @type {const} */ ([
    ['nothing is wrong', says(TEST, { isTaken: false }), null],
    ['one is taken before a command is picked', says(TEST, { isTaken: true }), { place: 'checks.p0.text', part: 'checks', fault: 'empty' }],
    ['a command is too long', says(TEST, { isTaken: true, text: 'x'.repeat(1001) }), { place: 'checks.p0.text', part: 'checks', fault: 'long' }],
    ['a check has no name', adds('', './check'), { place: 'checks.r1.name', part: 'checks', fault: 'empty' }],
  ])) {
    assert.deepEqual(stopOf(filled({ proposals: [OPEN] }, change)), stop, what);
  }
});

test('a refusal of the machine leads to the row that it is about, or to the list', () => {
  const form = filled({ proposals: [there('lint', 'npm run lint'), MARKED] }, adds('types', './check types'));
  /** @param {string | null} name @param {'name' | 'command' | null} field @param {import('../src/machine-commands.js').Part} [part] */
  const row = (name, field, part = 'checks') => /** @type {const} */ ({ is: 'row', name, place: { part, row: name === null ? null : 0, field }, why: 'long' });
  for (const [fault, place] of /** @type {const} */ ([
    [{ is: 'no_check' }, 'checks'],
    [{ is: 'name_taken', name: 'types' }, 'checks.r1.name'],
    [{ is: 'open', id: TEST }, 'checks.p1.text'],
    [row('test', 'command'), 'checks.p1.text'],
    [row('types', 'command'), 'checks.r1.text'],
    [row(null, null), 'checks'],
    [row(null, null, 'prepare'), 'prepare'],
  ])) {
    assert.equal(placeOf(form, fault), place);
  }
  assert.deepEqual(['checks.p1.text', 'checks.p0.text', 'checks.r1.name', 'prepare'].map((place) => isShown(form, place)), [true, false, true, false]);
});

const LINT = 'check:.:npm:lint';

/** The commands that a form would write, and those of the decisions that did not come true. @param {ProjectForm} form */
const comes = (form) => [linesOf(form).map(({ command }) => command), unmetOf(form).taken.map(({ command }) => command), unmetOf(form).left.map(({ command }) => command)];

test('once the project is another, what the person said of it holds, and what nothing asks for any more is told', () => {
  const before = { has_settings: true, proposals: [MARKED, proposed('lint', 'npm run lint', { is_marked: false })] };
  const typed = [says(TEST, { text: 'npm test -- --ci' }), says(LINT, { isTaken: true })];
  for (const [what, proposals, lines, unmet] of /** @type {const} */ ([
    ['the project names another command', [MARKED, proposed('lint', 'npm run lint:all', { is_marked: false })], ['npm test -- --ci', 'npm run lint:all'], []],
    ['a proposal is new, and one is no more', [MARKED, proposed('types', 'npm run types')], ['npm test -- --ci', 'npm run types'], ['npm run lint']],
    ['somebody took the same', [MARKED, there('lint', 'npm run lint')], ['npm test -- --ci'], []],
    ['somebody took it with another command', [MARKED, there('lint', 'npm run lint', { now: 'make lint' })], ['npm test -- --ci'], ['npm run lint']],
  ])) {
    const form = movedTo(filled(before, ...typed), standing({ has_settings: true, proposals }));
    assert.deepEqual(comes(form), [lines, unmet, []], what);
  }
});

test('what a person left out and the settings run meanwhile is told, and nothing where they run what they ran', () => {
  for (const [what, proposal, now, left] of /** @type {const} */ ([
    ['somebody took it', MARKED, there('test', 'npm test'), ['npm test']],
    ['somebody took what the project changed', CHANGED, there('test', 'npm test'), ['npm test']],
    ['the project names again what they run', CHANGED, there('test', 'npm run old'), []],
    ['the project proposes it no more', MARKED, there('lint', 'npm run lint'), []],
  ])) {
    const form = movedTo(filled({ has_settings: true, proposals: [proposal] }, says(TEST, { isTaken: false })), standing({ has_settings: true, proposals: [now] }));
    assert.deepEqual(comes(form), [[], [], left], what);
  }
});

test('a decision that did not come true is told until it can be made again, and is then as it was', () => {
  const without = standing({ has_settings: true, proposals: [] });
  const again = { has_settings: true, proposals: [FOUND] };
  const gone = movedTo(filled(again, says(TEST, { isTaken: true })), without);
  assert.deepEqual(comes(movedTo(gone, without)), [[], ['npm test'], []]);
  assert.deepEqual(comes(movedTo(gone, standing(again))), [['npm test'], [], []]);
  assert.deepEqual(comes(movedTo(gone, standing({ has_settings: true, proposals: [there('test', 'npm test')] }))), [[], [], []]);
});

test('the command of the project follows it through each of its changes, and one that the person wrote or picked stays', () => {
  const theirs = there('test', 'npm run all', { now: 'make test' });
  const either = open('test', ['pnpm test', 'yarn test']);
  const its = { isTaken: true };
  const own = { isTaken: true, text: 'npm test -- --ci' };
  const picked = { isTaken: true, text: 'pnpm test' };
  for (const [what, before, words, between, unmet, last, wanted] of /** @type {const} */ ([
    ['the row ran something else', FOUND, its, theirs, ['npm test'], 'npm run all', 'take'],
    ['the row ran something else, beside a command of the person', FOUND, own, theirs, ['npm test -- --ci'], 'npm run all', { set: 'npm test -- --ci' }],
    ['the row ran one of several commands', FOUND, its, { ...either, stands: 'there', now: 'pnpm test' }, ['npm test'], 'npm run all', 'take'],
    ['the project named several commands', FOUND, its, OPEN, [], 'npm run all', 'take'],
    ['the person had picked one of several', OPEN, picked, either, [], 'npm run all', { set: 'pnpm test' }],
    ['the project names alone what the person had picked', OPEN, picked, either, [], 'pnpm test', { set: 'pnpm test' }],
  ])) {
    const first = movedTo(filled({ has_settings: true, proposals: [before] }, says(TEST, words)), standing({ has_settings: true, proposals: [between] }));
    assert.deepEqual(comes(first)[1], unmet, what);
    const then = movedTo(first, standing({ has_settings: true, proposals: [proposed('test', last, { is_marked: false })] }));
    assert.deepEqual(wantedOf(then).proposals, { [TEST]: wanted }, what);
  }
});

test('a tick that nobody touched goes by what the machine recommends once the proposal says something else', () => {
  const script = [{ text: 'vitest run', more: 0 }];
  for (const [what, before, change, now, isTaken] of /** @type {const} */ ([
    ['its script can be shown whole by now', { ...CHANGED, is_marked: false, runs: [{ text: 'vitest', more: 900 }] }, {}, { ...CHANGED, runs: script }, true],
    ['its script can not be shown whole any more', { ...CHANGED, runs: script }, {}, { ...CHANGED, is_marked: false, runs: [{ text: 'vitest', more: 900 }] }, false],
    ['its row runs something else', CHANGED, {}, { ...CHANGED, now: 'npm run older', is_marked: false }, false],
    ['it says the same, and only new settings recommend it', MARKED, {}, FOUND, true],
    ['the person had taken the tick away', CHANGED, { isTaken: false }, { ...CHANGED, runs: script }, false],
  ])) {
    const form = movedTo(filled({ has_settings: true, proposals: [before] }, says(TEST, change)), standing({ has_settings: true, proposals: [now] }));
    assert.equal(form.typed.choices.get(TEST)?.isTaken, isTaken, what);
  }
});

test('a tick that the person set or took away stays, whatever the project proposed or the machine recommended for a while', () => {
  const marked = { ...CHANGED, runs: [{ text: 'vitest run', more: 0 }] };
  const unmarked = { ...CHANGED, is_marked: false, runs: [{ text: 'vitest', more: 900 }] };
  for (const [what, before, change, steps, isTaken] of /** @type {const} */ ([
    ['taken away', CHANGED, { isTaken: false }, [[unmarked], [marked]], false],
    ['set', unmarked, { isTaken: true }, [[marked], [{ ...unmarked, now: 'npm run older' }]], true],
    ['taken away, and the project did not propose it for a while', MARKED, { isTaken: false }, [[], [MARKED]], false],
    ['taken away, and the settings had it so for a while', CHANGED, { isTaken: false }, [[there('test', 'npm run old')], [CHANGED]], false],
    ['set by the machine alone, and the project did not propose it for a while', MARKED, {}, [[], [FOUND], [{ ...FOUND, runs: unmarked.runs }]], false],
  ])) {
    const form = steps.reduce(
      (/** @type {ProjectForm} */ at, proposals) => movedTo(at, standing({ has_settings: true, proposals })),
      filled({ has_settings: true, proposals: [before] }, says(TEST, change)),
    );
    assert.equal(form.typed.choices.get(TEST)?.isTaken, isTaken, what);
  }
});

test('what is said of one of two proposals of a name stays with its command, whatever they are numbered by then', () => {
  /** @param {readonly string[]} commands */
  const named = (...commands) => ({ has_settings: true, proposals: commands.map((command, at) => proposed('test', command, {
    id: at === 0 ? TEST : `${TEST}-${at + 1}`, row: at === 0 ? 'test' : `test-npm-${at + 1}`, name: 'test', is_marked: false,
  })) });
  for (const [what, now, lines, unmet] of /** @type {const} */ ([
    ['they changed places', named('npm run b', 'npm run a'), ['npm run b'], []],
    ['another one came before them', named('npm run c', 'npm run a', 'npm run b'), ['npm run b'], []],
    ['the one that was taken is no more', named('npm run a', 'npm run c'), [], ['npm run b']],
    ['only another one is left', named('npm run c'), [], ['npm run b']],
  ])) {
    const form = movedTo(filled(named('npm run a', 'npm run b'), says(`${TEST}-2`, { isTaken: true })), standing(now));
    assert.deepEqual(comes(form), [lines, unmet, []], what);
  }
});
