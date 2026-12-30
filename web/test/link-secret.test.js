// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { secretIn } from '../src/link-secret.js';

const SECRET = `yw_${'aZ0-_'.repeat(8)}abc`;

test('an address without the secret of a link has none, whatever else stands behind its mark', () => {
  for (const hash of ['', '#', '#main', '#yw_', `#${SECRET} and more`, `#${SECRET}.`]) {
    assert.equal(secretIn(hash), null, hash);
  }
});
