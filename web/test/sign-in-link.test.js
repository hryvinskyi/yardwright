// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { signInAddress } from '../src/sign-in-link.js';

test('the address to sign in at names the whole page to come back to, without its host', () => {
  const page = '/ui/kanban/items/7?view=list&q=a%20b+c#m-12';
  const address = new URL(signInAddress('/ui/login', `https://yw.example.com${page}`), 'https://yw.example.com');
  assert.equal(address.pathname, '/ui/login');
  assert.deepEqual([...address.searchParams], [['next', page]]);
});

test('a page whose address is too long for a link is not named: signing in leads to the first page', () => {
  const page = (/** @type {number} */ length) => `/ui/search?q=${'a'.repeat(length - 13)}`;
  const at = (/** @type {number} */ length) => signInAddress('/ui/login', `https://yw.example.com${page(length)}`);
  assert.equal(new URL(at(2000), 'https://yw.example.com').searchParams.get('next'), page(2000));
  assert.equal(at(2001), '/ui/login');
});
