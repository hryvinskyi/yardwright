// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { asksNothing, fileSays, formOf, movedTo, stopOf, wantedOf } from '../src/machine-pool-form.js';
import { standsSaid } from '../src/machine-pool-words.js';
import { DEFAULTS, fields, standing, stands, standsWithout } from './machine-pool-sample.js';

/** @typedef {import('../src/machine-pool-form.js').Typed} Typed */

/** A form of this pool with what was typed into it. @param {object} raw @param {Partial<Typed>} [typed] */
const filled = (raw, typed = {}) => {
  const form = formOf(standing(raw));
  return { ...form, typed: { ...form.typed, ...typed } };
};

/** The least that makes a pool. */
const LEAST = Object.freeze({ count: '3', prepare: './scripts/prepare', reset: './scripts/reset' });

const NOTHING = Object.freeze({ idle: null, idle_after: null, root: null, prefix: null, base: null });

test('a field in which nothing is typed is asked for as no key, and what holds then is not written for the person', () => {
  assert.deepEqual(wantedOf(filled(standsWithout(), { ...LEAST, idle: ' \n', prefix: ' ' })), { ...LEAST, count: 3, ...NOTHING });
  assert.deepEqual(wantedOf(filled(stands(), { root: '', idle: './scripts/stop' })), { ...LEAST, count: 3, ...NOTHING, idle: './scripts/stop', idle_after: '1h' });
});

test('blank space around a field of one line is not asked for, and that of a command is', () => {
  const wanted = wantedOf(filled(standsWithout(), { ...LEAST, count: ' 3 ', reset: './scripts/reset \n', root: ' ../pool ', base: ' origin/next\t' }));
  assert.deepEqual(wanted, { ...NOTHING, count: 3, prepare: './scripts/prepare', reset: './scripts/reset \n', root: '../pool', base: 'origin/next' });
  assert.ok(asksNothing(filled(stands({ says: { fields: fields({ root: { is: ' ../pool' } }) } }))), 'what the file says so stays so');
});

test('a field that only the file shows is left as it is, and nothing typed asks for nothing where there is a pool', () => {
  const inFile = stands({ says: { fields: fields({ prepare: 'in_file' }) } });
  assert.ok(asksNothing(filled(inFile)));
  const more = filled(inFile, { count: '4' });
  assert.deepEqual([asksNothing(more), stopOf(more), wantedOf(more).prepare], [false, null, null]);
  assert.equal(asksNothing(filled(standsWithout())), false, 'a pool that is not there is not what nothing typed says');
});

test('what cannot be so is said at its field before it is sent', () => {
  const nameless = standsWithout({ defaults: { ...DEFAULTS, root: null } });
  for (const [what, typed, stop, raw] of /** @type {readonly [string, Partial<Typed>, [string, string] | null, object?][]} */ ([
    ['the least that makes a pool', {}, null],
    ['no number', { count: '' }, ['count', 'empty']],
    ['no worktree', { count: '0' }, ['count', 'range']],
    ['the most worktrees', { count: '32' }, null],
    ['one too many', { count: '33' }, ['count', 'range']],
    ['a part of a worktree', { count: '2.5' }, ['count', 'range']],
    ['no command that prepares', { prepare: ' ' }, ['prepare', 'empty']],
    ['no command that resets', { reset: '' }, ['reset', 'empty']],
    ['no folder where the checkout has no name', {}, ['root', 'empty'], nameless],
    ['a folder there', { root: '../pool' }, null, nameless],
    ['the longest command', { prepare: 'é'.repeat(500) }, null],
    ['a longer one, counted in bytes', { prepare: `${'é'.repeat(500)}x` }, ['prepare', 'long']],
    ['a command of two lines', { idle: 'x\ny' }, null],
    ['a tab in a command', { idle: 'x\ty' }, ['idle', 'character']],
    ['a folder of two lines', { root: '../a\nb' }, ['root', 'character']],
    ['a time of two units', { idle_after: '1h30m' }, null],
    ['a time without its unit', { idle_after: '30' }, ['idle_after', 'no_duration']],
    ['no time', { idle_after: '0h0m' }, ['idle_after', 'no_duration']],
    ['a name with every sign it can have', { prefix: 'a9._-' }, null],
    ['a name that begins with none it can', { prefix: '-a' }, ['prefix', 'no_names']],
    ['a capital letter', { prefix: 'Tree' }, ['prefix', 'no_names']],
    ['the longest name of nine', { count: '9', prefix: 'a'.repeat(63) }, null],
    ['the same of ten', { count: '10', prefix: 'a'.repeat(63) }, ['prefix', 'no_names']],
    ['a ref that reads as an option', { base: '-f' }, ['base', 'no_ref']],
    ['a ref of two words', { base: 'origin main' }, ['base', 'no_ref']],
  ])) {
    const said = stopOf(filled(raw ?? standsWithout(), { ...LEAST, ...typed }));
    assert.deepEqual(said === null ? null : [said.place, said.fault], stop, what);
  }
});

test('when the file changed meanwhile, what was typed goes on beside what it says now, and the rest is the file’s', () => {
  const form = filled(stands(), { count: '5', root: '../trees' });
  const later = { digest: 'b'.repeat(64) };
  for (const [what, now, asked, says] of /** @type {readonly [string, object, object | null, [string, string][]][]} */ ([
    [
      'another field changed',
      stands({ ...later, says: { fields: fields({ reset: { is: './scripts/clean' } }) } }),
      { ...LEAST, ...NOTHING, count: 5, reset: './scripts/clean', idle_after: '1h', root: '../trees' },
      [['count', '3'], ['root', '../pool']],
    ],
    ['the same was written there', stands({ ...later, says: { fields: fields({ count: 5, root: { is: '../trees' } }) } }), null, []],
    [
      'only the file changes one of them by now',
      stands({ ...later, says: { fields: fields({ count: 5, root: 'in_file' }) } }),
      null,
      [['root', 'something that this form does not show']],
    ],
    [
      'the pool is gone',
      standsWithout(later),
      { ...NOTHING, count: 5, prepare: null, reset: null, root: '../trees' },
      [['count', 'no pool'], ['root', 'nothing']],
    ],
  ])) {
    const moved = movedTo(form, standing(now));
    assert.deepEqual(asksNothing(moved) ? null : wantedOf(moved), asked, what);
    assert.deepEqual([...fileSays(moved)], says, what);
  }
  assert.equal(fileSays(form).size, 0, 'nothing is said beside the file the person began with');
});

test('how far the worktrees are is said until all of them are ready, and what to do where they do not get so', () => {
  const said = (/** @type {number} */ ready, /** @type {boolean} */ isPreparing, isTold = true) => {
    const { words, remedy } = standsSaid({ count: 3, ready, isPreparing, isTold });
    return [words, remedy?.command ?? null];
  };
  const [preparing, none] = said(1, true);
  assert.match(preparing ?? '', /being prepared there\. Ready so far: 1 of 3\./);
  assert.equal(none, null);
  const [ended, command] = said(1, false);
  assert.match(ended ?? '', /^Not ready: 2 of 3 worktrees\. None is being prepared now\. Run yw worktree prepare there with a name /);
  assert.equal(command, 'yw worktree list', 'a command for all of them would prepare the ready ones again');
  assert.deepEqual(said(3, false), ['All 3 worktrees are ready.', null]);
  assert.match(said(1, true, false)[0] ?? '', /did not tell this when it was last asked/);
});
