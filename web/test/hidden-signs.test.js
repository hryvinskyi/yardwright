// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { hasHiddenSigns, withSignsShown } from '../src/hidden-signs.js';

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

test('the signs that nobody sees are written out, and those that make a picture stay as they are', () => {
  assert.equal(withSignsShown('Fix \u202egnp.exe\u200b now'), 'Fix [U+202E]gnp.exe[U+200B] now');
  assert.equal(withSignsShown('Tag \u{e0041}'), 'Tag [U+E0041]');
  const pictures = '\u26a0\ufe0f and \u{1f469}\u200d\u{1f4bb}';
  assert.equal(withSignsShown(pictures), pictures);
});
