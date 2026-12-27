// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { spending, spendingWords } from '../src/kanban-spending.js';

/** @param {number} taken @param {number | null} [limit] @param {boolean} [partial] */
const measure = (taken, limit = null, partial = false) => ({ taken, partial, limit });

/**
 * What the run is said to have taken, by its name.
 * @param {Record<string, unknown>} over the measures other than of a run that took nothing
 * @returns {Record<string, string>}
 */
const told = (over) => Object.fromEntries(
  spendingWords(spending({ time_ms: measure(0), cost_micros: measure(0), tokens: measure(0), fixes: measure(0), ...over }, '$'))
    .map(({ name, words }) => [name, words]),
);

test('what a run took is told beside the most it may take, where there is a most', () => {
  const limited = told({
    time_ms: measure(2_460_000, 7_200_000), cost_micros: measure(1_420_000, 10_000_000), tokens: measure(1_240_000, 5_000_000), fixes: measure(1, 3),
  });
  assert.deepEqual(limited, { Worked: '41 min of 2 h', Cost: '$1.42 of $10.00', Tokens: '1.2M of 5M', 'Fix rounds': '1 of 3' });
  assert.deepEqual(told({}), { Worked: 'under a second', Cost: '$0.00', Tokens: '0', 'Fix rounds': '0' });
});

test('a sum with a part nobody told is the least it can be, and nothing known is not told as nothing taken', () => {
  assert.equal(told({ cost_micros: measure(1_420_000, 10_000_000, true) }).Cost, 'at least $1.42 of $10.00');
  assert.equal(told({ cost_micros: measure(0, 10_000_000, true) }).Cost, 'unknown, $10.00 at most');
  assert.equal(told({ tokens: measure(0, null, true) }).Tokens, 'unknown');
});

test('a cost under a cent is not told as none', () => {
  assert.equal(told({ cost_micros: measure(4_200) }).Cost, '$0.0042');
  assert.equal(told({ cost_micros: measure(10_000) }).Cost, '$0.01');
});
