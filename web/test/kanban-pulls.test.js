import assert from 'node:assert/strict';
import { test } from 'node:test';

import { isMeant, pull, pullWords } from '../src/kanban-pulls.js';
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

test('a pull request comes with the repository of the project that holds it, where the server says one', () => {
  const raw = { pr: { label: 'web#14', title: 'acme/web#14', main: { href: 'https://github.com/acme/web/pull/14', outside: true }, out: null }, state: 'open' };
  assert.equal(pull({ ...raw, repository: 'web' }, '$').repositoryId, 'web');
  assert.equal(pull(raw, '$').repositoryId, null);
});

/** @type {[string, Parameters<typeof isMeant>[1], string | null, boolean][]} */
const MEANT = [
  ['its full name, in letters of another case', { number: 14, path: 'Acme/Web', repositoryId: null }, 'web', true],
  ['the full name of one in another repository', { number: 14, path: 'acme/api', repositoryId: 'web' }, 'web', false],
  ['its number, on a machine that listens in its repository', { number: 14, path: null, repositoryId: 'web' }, 'web', true],
  ['its number, on a machine that listens in another', { number: 14, path: null, repositoryId: 'api' }, 'web', false],
  ['its number, before a machine is chosen', { number: 14, path: null, repositoryId: null }, 'web', true],
  ['its number, while its repository is not known', { number: 14, path: null, repositoryId: 'api' }, null, true],
];

for (const [what, meant, repositoryId, is] of MEANT) {
  test(`a pull request ${is ? 'is' : 'is not'} meant by ${what}`, () => {
    assert.equal(isMeant(pullOf('acme/web#14', { repositoryId }), meant), is);
  });
}
