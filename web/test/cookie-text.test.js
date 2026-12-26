import assert from 'node:assert/strict';
import { test } from 'node:test';

import { cookieValue } from '../src/cookie-text.js';

test('a cookie is read by its exact name', () => {
  assert.equal(cookieValue('a=1; dibs_tz=120 ; b=2', 'dibs_tz'), '120');
  assert.equal(cookieValue('dibs_tz_old=5; x=dibs_tz=7', 'dibs_tz'), null);
  assert.equal(cookieValue('', 'dibs_tz'), null);
});
