import assert from 'node:assert/strict';
import { test } from 'node:test';

import { focusIndex } from '../src/focus-return.js';

test("the focus goes back to the element with the same id, or else the link with the same address, or else the heading", () => {
  const candidates = [
    { id: '', href: '/ui/claims/7', heading: false },
    { id: 'slot-deploy', href: '', heading: false },
    { id: 'reason', href: '/ui/claims/12', heading: false },
    { id: '', href: '', heading: true },
  ];
  assert.equal(focusIndex({ id: 'slot-deploy', href: '', heading: false }, candidates), 1);
  assert.equal(focusIndex({ id: 'reason', href: '/ui/claims/7', heading: false }, candidates), 2, 'the id wins');
  assert.equal(focusIndex({ id: 'gone', href: '/ui/claims/7', heading: false }, candidates), 0);
  assert.equal(focusIndex({ id: '', href: '', heading: true }, candidates), 3);
  assert.equal(focusIndex({ id: '', href: '', heading: false }, candidates), -1, 'an empty id or address matches nothing');
  assert.equal(focusIndex({ id: 'gone', href: '/ui/queue', heading: false }, candidates), -1);
});
