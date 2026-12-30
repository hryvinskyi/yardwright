// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { translationIn } from '../src/translation.js';

const { tr, trOf, trWith, trCount } = translationIn('uk', {
  'Runs on {host}': 'Прогони на {host}',
  'Name [an editor]': 'Назва',
  '{count} runs on {host}': { one: '{host}: {count} прогін', few: '{host}: {count} прогони', many: '{host}: {count} прогонів', other: '{host}: {count} прогону' },
});

test('a text is read in the language of the page, and in English when the language lacks it', () => {
  assert.equal(tr('Runs on {host}', { host: 'build' }), 'Прогони на build');
  assert.equal(tr('Files on {host}', { host: 'build' }), 'Files on build');
  assert.deepEqual([trOf('an editor', 'Name'), trOf('a person', 'Name')], ['Назва', 'Name']);
});

test('a value stands in its place as it is, also when it reads like a place, and may be something drawn', () => {
  assert.equal(tr('Runs on {host}', { host: '{host}' }), 'Прогони на {host}');
  const drawn = { type: 'b' };
  assert.deepEqual(trWith('Runs on {host}', { host: drawn }), ['Прогони на ', drawn]);
});

test('an amount is told as the language tells it', () => {
  const told = (/** @type {typeof trCount} */ count) => [1, 2, 5, 11, 21, 0].map((amount) => count('One run on {host}', '{count} runs on {host}', amount, { host: 'build' }));
  assert.deepEqual(told(trCount), ['build: 1 прогін', 'build: 2 прогони', 'build: 5 прогонів', 'build: 11 прогонів', 'build: 21 прогін', 'build: 0 прогонів']);
  assert.deepEqual(told(translationIn('en', {}).trCount), ['One run on build', '2 runs on build', '5 runs on build', '11 runs on build', '21 runs on build', '0 runs on build']);
});

test('a number is written as the language of the page writes it', () => {
  const written = (/** @type {string} */ language) => translationIn(language, {}).trNumber(1234.5);
  assert.deepEqual([written('uk'), written('en')], ['1\u00a0234,5', '1,234.5']);
});
