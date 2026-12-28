import assert from 'node:assert/strict';
import { test } from 'node:test';

import { coloured, labelNamed, labelsFor, onCard } from '../src/kanban-labels.js';

test('a card shows three labels by name, and names the others behind their count', () => {
  const three = coloured(['bug', 'docs', 'needs design'], []);
  assert.deepEqual(onCard(three), { shown: three, others: [] });
  const five = [...three, ...coloured(['team/ui', 'ui'], [])];
  assert.deepEqual(onCard(five), { shown: three, others: ['team/ui', 'ui'] });
});

/** @type {[string, string, string[], string | null, boolean][]} */
const TYPED = [
  ['nothing finds every label and means none', '', ['bug', 'team/ui', 'ui'], null, false],
  ['a part of one name means that label, and can be a new one', 'bu', ['bug'], 'bug', true],
  ['a part of several names means none of them', 'u', ['bug', 'team/ui', 'ui'], null, true],
  ['a whole name means its label, though another holds it too', ' UI ', ['team/ui', 'ui'], 'ui', false],
  ['a name nobody gave is a new one', 'Needs  design', [], null, true],
];

for (const [what, typed, names, meant, isNew] of TYPED) {
  test(`of what is typed to find a label, ${what}`, () => {
    const found = labelsFor(coloured(['bug', 'team/ui', 'ui'], []), labelNamed(typed));
    assert.deepEqual([found.shown.map(({ name }) => name), found.meant?.name ?? null, found.isNew], [names, meant, isNew]);
  });
}

test('a label is known by its name in small letters with single spaces', () => {
  assert.equal(labelNamed('  Needs   Design '), 'needs design');
  assert.equal(labelNamed('CAFE\u0301'), 'caf\u00e9', 'a letter and its mark are one sign');
});
