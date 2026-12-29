// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { hasHiddenSigns } from '../src/hidden-signs.js';

test('a text that may not read as it runs is told from one that does', () => {
  for (const [what, sign] of /** @type {const} */ ([
    ['turns the order of what follows', '\u202e'],
    ['has no width', '\u200b'],
    ['breaks a line without being a line break', '\u2028'],
    ['marks an annotation', '\ufff9'],
    ['tags a text unseen', '\u{e0041}'],
  ])) {
    assert.equal(hasHiddenSigns(`./check ${sign}unit`), true, what);
  }
  assert.equal(hasHiddenSigns('./check "éü — 猫 😀"\n./check lint'), false);
});
