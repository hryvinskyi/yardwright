// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import {
  asksNothing, formOf, isFull, isNewToOlder, placeOf, stopOf, wantedOf, withMoved, withRow, withWords, withoutRow,
} from '../src/machine-commands-form.js';
import { fileSays, movedTo } from '../src/machine-commands-moved.js';
import { faultSaid } from '../src/machine-commands-words.js';
import { named, standing } from './machine-commands-sample.js';

/** @typedef {import('../src/machine-commands-form.js').TypedParts} TypedParts */
/** @typedef {import('../src/machine-commands.js').Part} Part */

/** A form of these commands with what was typed into it, step by step. @param {object} over @param {readonly ((typed: TypedParts) => TypedParts)[]} steps */
const typedInto = (over, ...steps) => {
  const form = formOf(standing(over));
  return { ...form, typed: steps.reduce((typed, step) => step(typed), form.typed) };
};

/** The key of a row, by its place in its part. @param {TypedParts} typed @param {Part} part @param {number} at */
const keyAt = (typed, part, at) => typed[part]?.[at]?.key ?? '';

/** @param {Part} part @param {number} at @param {-1 | 1} by @returns {(typed: TypedParts) => TypedParts} */
const moves = (part, at, by) => (typed) => withMoved(typed, part, keyAt(typed, part, at), by);

/** @param {Part} part @param {number} at @returns {(typed: TypedParts) => TypedParts} */
const removes = (part, at) => (typed) => withoutRow(typed, part, keyAt(typed, part, at));

/** @param {Part} part @param {number} at @param {{ name?: string, text?: string }} words @returns {(typed: TypedParts) => TypedParts} */
const types = (part, at, words) => (typed) => withWords(typed, part, keyAt(typed, part, at), words);

/** @param {Part} part @returns {(typed: TypedParts) => TypedParts} */
const adds = (part) => (typed) => withRow(typed, part);

/** A form whose part has one row more, of these words. @param {Part} part @param {{ name?: string, text?: string }} words @param {object} [over] */
const withOne = (part, words, over) => {
  const added = typedInto(over ?? {}, adds(part));
  return { ...added, typed: types(part, (added.typed[part]?.length ?? 0) - 1, words)(added.typed) };
};

const UNIT = { was: 0, ...named('unit', './check unit') };
const LINT = { was: 1, ...named('lint', './check lint') };
const TYPES = { was: 2, ...named('types', './check types') };

test('a row of the file is known by its place there, whatever becomes of it and of its neighbours', () => {
  for (const [what, steps, checks] of /** @type {const} */ ([
    ['the first goes down', [moves('checks', 0, 1)], [LINT, UNIT, TYPES]],
    ['the last goes up', [moves('checks', 2, -1)], [UNIT, TYPES, LINT]],
    ['one is removed', [removes('checks', 0)], [LINT, TYPES]],
    ['one is renamed and moved', [types('checks', 0, { name: 'units' }), moves('checks', 0, 1)], [LINT, { ...UNIT, name: 'units' }, TYPES]],
    ['one is new, and goes up', [adds('checks'), types('checks', 3, named('docs', '')), types('checks', 3, { text: './check docs' }), moves('checks', 3, -1)], [UNIT, LINT, { was: null, ...named('docs', './check docs') }, TYPES]],
    ['one is written anew in the place of a removed one', [removes('checks', 2), adds('checks'), types('checks', 2, { name: 'types', text: './check types' })], [UNIT, LINT, { ...TYPES, was: null }]],
  ])) {
    assert.deepEqual(wantedOf(typedInto({}, ...steps)), { checks }, what);
  }
});

test('nothing goes past the ends of a list', () => {
  assert.ok(asksNothing(typedInto({}, moves('checks', 0, -1), moves('checks', 2, 1))));
  assert.ok(asksNothing(typedInto({}, moves('variables', 0, -1), moves('variables', 0, 1))));
});

test('only the parts that were changed are asked for, a row of one text by its place in the file too, and none that the file alone changes', () => {
  const form = typedInto({ prepare: 'in_file' }, adds('prepare'), moves('commands', 0, 1), adds('copy'), types('copy', 0, { text: 'local.conf' }));
  assert.deepEqual(wantedOf(form), {
    commands: [{ was: 1, text: './tool show' }, { was: 0, text: './tool list' }],
    copy: [{ was: null, text: 'local.conf' }],
  });
  assert.equal(asksNothing(form), false);
  assert.ok(asksNothing(typedInto({}, moves('checks', 0, 1), moves('checks', 1, -1))), 'moved there and back');
});

test('what is beyond the bounds of the form is said at its field before it is sent', () => {
  const rows = (/** @type {number} */ most) => ({ rows: Array.from({ length: most }, (_, at) => `T_${at}`) });
  for (const [what, form, stop] of /** @type {const} */ ([
    ['the longest name', withOne('checks', { name: '猫'.repeat(60), text: 'x' }), null],
    ['a longer one', withOne('checks', { name: 'n'.repeat(61), text: 'x' }), ['checks.r4.name', 'long']],
    ['the longest command', withOne('checks', { name: 'n', text: 'é'.repeat(500) }), null],
    ['a longer one, counted in bytes', withOne('checks', { name: 'n', text: `${'é'.repeat(500)}x` }), ['checks.r4.text', 'long']],
    ['blank space for a name', withOne('checks', { name: ' ', text: 'x' }), ['checks.r4.name', 'empty']],
    ['a command that says nothing', withOne('checks', { name: 'n', text: '\n' }), ['checks.r4.text', 'empty']],
    ['a command of two lines', withOne('checks', { name: 'n', text: 'x\ny' }), null],
    ['a tab in a command', withOne('checks', { name: 'n', text: 'x\ty' }), ['checks.r4.text', 'character']],
    ['a name that another row has', withOne('checks', { name: 'unit', text: 'x' }), ['checks.r4.name', 'twice']],
    ['no check at all', typedInto({}, removes('checks', 0), removes('checks', 0), removes('checks', 0)), ['checks', 'none_left']],
    ['no variable at all', typedInto({}, removes('variables', 0)), null],
    ['the longest command of an agent', withOne('commands', { text: 'x'.repeat(200) }), null],
    ['a longer one', withOne('commands', { text: 'x'.repeat(201) }), ['commands.r3.text', 'long']],
    ['a command of an agent in two lines', withOne('commands', { text: 'x\ny' }), ['commands.r3.text', 'character']],
    ['a command that an agent may run already', withOne('commands', { text: './tool list' }), ['commands.r3.text', 'twice']],
    ['a variable of every sign it can have', withOne('variables', { text: '_aZ9' }), null],
    ['a variable that begins with a digit', withOne('variables', { text: '9A' }), ['variables.r2.text', 'character']],
    ['a variable with its value', withOne('variables', { text: 'A=1' }), ['variables.r2.text', 'character']],
    ['the longest variable', withOne('variables', { text: 'A'.repeat(100) }), null],
    ['a longer one', withOne('variables', { text: 'A'.repeat(101) }), ['variables.r2.text', 'long']],
    ['a path of nothing', withOne('copy', { text: '' }), ['copy.r1.text', 'empty']],
    ['one row too many', withOne('copy', { text: 'local.conf' }, { copy: rows(50) }), ['copy', 'many']],
    ['a row beyond the bounds in a part that stays as it is', typedInto({ commands: { rows: ['x\ty'] } }, removes('variables', 0)), null],
  ])) {
    const said = stopOf(form);
    assert.deepEqual(said === null ? null : [said.place, said.fault], stop, what);
  }
  assert.deepEqual([isFull('copy', 49), isFull('copy', 50), isFull('checks', 19), isFull('checks', 20)], [false, true, false, true]);
});

test('what the machine refuses is found at the row it was made of, wherever that stands', () => {
  const { typed } = typedInto({}, moves('checks', 0, 1));
  for (const [place, at] of /** @type {const} */ ([
    [{ part: 'checks', row: 1, field: 'command' }, 'checks.r1.text'],
    [{ part: 'checks', row: 0, field: 'was' }, 'checks.r2.name'],
    [{ part: 'variables', row: 0, field: null }, 'variables.r1.text'],
    [{ part: 'checks', row: null, field: null }, 'checks'],
    [{ part: 'checks', row: 9, field: 'name' }, 'checks'],
  ])) {
    assert.equal(placeOf(typed, place), at);
  }
  const spot = placeOf(typed, { part: 'variables', row: 0, field: 'was' });
  assert.equal(spot, 'variables.r1.text');
  assert.match(faultSaid('variables', spot, 'was'), /does not know which row of its file this was/);
});

test('a file that gets a part no older yw reads is told apart', () => {
  assert.equal(isNewToOlder(withOne('copy', { text: 'local.conf' })), true);
  assert.equal(isNewToOlder(withOne('clean_up', { name: 'stop', text: './stop' })), true);
  assert.equal(isNewToOlder(withOne('copy', { text: 'local.conf' }, { copy: { rows: ['other.conf'] } })), false);
  assert.equal(isNewToOlder(withOne('prepare', { name: 'make', text: './make' })), false);
});

/** What a form asks for once the file changed. @param {ReturnType<typeof typedInto>} form @param {object} over what the file says now */
const askedAfter = (form, over) => wantedOf(movedTo(form, standing({ digest: 'b'.repeat(64), ...over })));

test('when the file changed meanwhile, what was typed goes on beside what it says now', () => {
  const renamed = typedInto({}, types('checks', 0, { name: 'units' }));
  const rows = (/** @type {ReturnType<typeof named>[]} */ ...all) => ({ checks: { rows: all } });
  const [unit, lint, all] = [named('unit', './check unit'), named('lint', './check lint'), named('types', './check types')];
  for (const [what, now, asked] of /** @type {const} */ ([
    ['the rows changed places', rows(all, lint, unit), { checks: [{ ...UNIT, name: 'units', was: 2 }, LINT, { ...TYPES, was: 0 }] }],
    ['a row nobody typed into says something else', rows(unit, named('lint', './check all'), all), { checks: [{ ...UNIT, name: 'units' }, { ...LINT, command: './check all' }, TYPES] }],
    ['a row nobody typed into is gone', rows(unit, all), { checks: [{ ...UNIT, name: 'units' }, { ...TYPES, was: 1 }] }],
    ['the row that was typed into is gone', rows(lint, all), { checks: [{ ...UNIT, name: 'units', was: null }, { ...LINT, was: 0 }, { ...TYPES, was: 1 }] }],
    ['there is a new row', rows(unit, lint, all, named('docs', './check docs')), { checks: [{ ...UNIT, name: 'units' }, LINT, TYPES, { was: 3, ...named('docs', './check docs') }] }],
    ['somebody wrote the same', rows(named('units', './check unit'), lint, all), {}],
    ['only the file changes it now', { checks: 'in_file' }, {}],
    ['another part says something else', { variables: { rows: ['OTHER_HOME'] } }, { checks: [{ ...UNIT, name: 'units' }, LINT, TYPES] }],
  ])) {
    assert.deepEqual(askedAfter(renamed, now), asked, what);
  }
  const docs = withOne('checks', { name: 'docs', text: './check docs' });
  assert.deepEqual(askedAfter(docs, rows(unit, lint, all, named('docs', './check docs'))), {}, 'a new row that somebody added too');
  const dropped = typedInto({}, removes('checks', 0));
  assert.deepEqual(askedAfter(dropped, rows(lint, unit, all)), { checks: [{ ...LINT, was: 0 }, TYPES] }, 'a removed row stays removed');
});

test('what the file says now is told at the parts where something else was typed', () => {
  const renamed = typedInto({}, types('checks', 0, { name: 'units' }));
  assert.deepEqual([...fileSays(renamed)], [], 'nothing while the file is the one the person began with');
  const now = { checks: { rows: [named('unit', './check all')] }, variables: { rows: [] } };
  assert.deepEqual([...fileSays(movedTo(renamed, standing(now)))], [['checks', 'unit: ./check all']]);
  assert.deepEqual([...fileSays(movedTo(typedInto({}, removes('commands', 0)), standing({ commands: { rows: [] } })))], []);
  assert.deepEqual([...fileSays(movedTo(renamed, standing({ checks: 'in_file' }))).keys()], ['checks']);
});
