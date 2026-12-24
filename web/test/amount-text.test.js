import assert from 'node:assert/strict';
import { test } from 'node:test';

import { lengthText, runningText, sizeText } from '../src/amount-text.js';

test('a length is told by its two largest units, and one under a second not at all', () => {
  const told = [999, 1000, 59_999, 60_000, 125_000, 3_600_000, 3_780_000].map(lengthText);
  assert.deepEqual(told, [null, '1 s', '59 s', '1 min', '2 min 5 s', '1 h', '1 h 3 min']);
});

test('a running clock shows hours once there are any, and never runs backwards', () => {
  assert.deepEqual([-4000, 7000, 750_000, 3_723_000].map(runningText), ['0:00', '0:07', '12:30', '1:02:03']);
});

test('a size is told in the unit that keeps it short', () => {
  assert.deepEqual([1, 999, 1000, 142_883, 999_499, 999_500, 3_100_000].map(sizeText), ['1 byte', '999 bytes', '1 KB', '143 KB', '999 KB', '1.0 MB', '3.1 MB']);
});
