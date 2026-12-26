import assert from 'node:assert/strict';
import { test } from 'node:test';

import { matching } from '../src/palette-commands.js';

/** @param {string} label @param {Partial<import('../src/palette-commands.js').Command>} [more] */
const command = (label, more = {}) => ({ label, run: () => {}, ...more });

/** @param {readonly import('../src/palette-commands.js').Command[]} commands @param {string} typed */
const labels = (commands, typed) => matching(commands, typed).map(({ label }) => label);

const OF_CARD = { about: '#42 · Late fees on invoices' };
const COMMANDS = [
  command('Add a comment', OF_CARD),
  command('Start a new run', OF_CARD),
  command('New item'),
  command('Go to Agents'),
  command('Use dark colours', { also: 'theme appearance' }),
];

test('with nothing typed the first of what is on offer is listed, in its order', () => {
  assert.deepEqual(labels(COMMANDS, '  '), COMMANDS.map(({ label }) => label));
  assert.equal(matching(Array.from({ length: 20 }, (_, at) => command(`Do ${at}`)), '').length, 10);
});

test('what begins with the words typed stands before what only holds them', () => {
  assert.deepEqual(labels(COMMANDS, 'new'), ['New item', 'Start a new run']);
});

test('every word typed begins a word of the command, in any order and case', () => {
  assert.deepEqual(labels(COMMANDS, 'AGENTS go'), ['Go to Agents']);
  assert.deepEqual(labels(COMMANDS, 'go nowhere'), []);
  assert.deepEqual(labels(COMMANDS, 'gents'), []);
});

test('a command is found by the other words people use for it', () => {
  assert.deepEqual(labels(COMMANDS, 'theme'), ['Use dark colours']);
});

test('the item narrows what is done to it, and alone is left to the search', () => {
  assert.deepEqual(labels(COMMANDS, 'comment 42'), ['Add a comment']);
  assert.deepEqual(labels(COMMANDS, '#42'), []);
  assert.deepEqual(labels(COMMANDS, 'late fees'), []);
});

test('signs alone find nothing to do', () => {
  assert.deepEqual(labels(COMMANDS, '#'), []);
});
