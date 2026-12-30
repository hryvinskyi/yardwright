import assert from 'node:assert/strict';
import { test } from 'node:test';

import { isMeant, pullWords } from '../src/kanban-pulls.js';
import { pullOf } from './kanban-sample.js';

test('a card names the first pull request by its number and the others in full, and says nothing without one', () => {
  const first = pullOf('acme/widgets#57');
  const words = pullWords([first, pullOf('acme/tools/gadgets#8', { state: 'merged' })]);
  assert.deepEqual(
    { ...words, link: words?.link.href },
    { link: first.pr.main.href, repository: 'acme/widgets', number: '#57', state: 'open', others: ['acme/tools/gadgets#8, merged'] },
  );
  assert.equal(pullWords([]), null);
});

/** @type {[string, Parameters<typeof isMeant>[1], boolean][]} */
const MEANT = [
  ['its full name, in letters of another case', { number: 14, path: 'Acme/Web' }, true],
  ['the full name of one in another repository', { number: 14, path: 'acme/api' }, false],
  ['its number, while no repository is named', { number: 14, path: null }, true],
];

for (const [what, meant, is] of MEANT) {
  test(`a pull request ${is ? 'is' : 'is not'} meant by ${what}`, () => {
    assert.equal(isMeant(pullOf('acme/web#14'), meant), is);
  });
}
