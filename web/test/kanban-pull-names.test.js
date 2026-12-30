import assert from 'node:assert/strict';
import { test } from 'node:test';

import { pullNamed } from '../src/kanban-pull-names.js';

/** @type {[string, ReturnType<typeof pullNamed>][]} */
const TYPED = [
  ['12', { number: 12, path: null }],
  [' #12 ', { number: 12, path: null }],
  ['acme/widgets#12', { number: 12, path: 'acme/widgets' }],
  ['acme/tools/gadgets#8', { number: 8, path: 'acme/tools/gadgets' }],
  ['https://github.com/acme/widgets/pull/12', { number: 12, path: 'acme/widgets' }],
  ['github.com/acme/widgets/pull/12/files?w=1#diff', { number: 12, path: 'acme/widgets' }],
  ['0', null],
  ['round', null],
  ['acme/widgets', null],
  ['https://github.com/acme/widgets/issues/12', null],
  ['https://git.example.com/acme/widgets/pull/12', null],
];

for (const [typed, name] of TYPED) {
  test(`“${typed}” ${name === null ? 'names no pull request' : `names #${name.number} of ${name.path ?? 'no repository in particular'}`}`, () => {
    assert.deepEqual(pullNamed(typed), name);
  });
}
