// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { linkOf } from '../src/join-link.js';
import { secretIn } from '../src/link-secret.js';

const SECRET = `yw_${'aZ0-_'.repeat(8)}abc`;

test('the link of an invitation has its secret where no server is sent it, and the page finds it there', () => {
  const link = new URL(linkOf('https://yw.example.com', SECRET));
  assert.equal(`${link.origin}${link.pathname}${link.search}`, 'https://yw.example.com/ui/join');
  assert.equal(secretIn(link.hash), SECRET);
});
