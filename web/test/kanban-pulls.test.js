import assert from 'node:assert/strict';
import { test } from 'node:test';

import { pullWords } from '../src/kanban-pulls.js';
import { named } from './kanban-sample.js';

test('a card names the first pull request by its number and the others in full, and says nothing without one', () => {
  const first = { pr: named('widgets#57', 'acme/widgets#57'), state: /** @type {const} */ ('open') };
  const words = pullWords([first, { pr: named('gadgets#8', 'acme/tools/gadgets#8'), state: 'merged' }]);
  assert.deepEqual(
    { ...words, link: words?.link.href },
    { link: first.pr.main.href, repository: 'acme/widgets', number: '#57', state: 'open', others: ['acme/tools/gadgets#8, merged'] },
  );
  assert.equal(pullWords([]), null);
});
