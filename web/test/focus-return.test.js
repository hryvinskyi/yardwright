import assert from 'node:assert/strict';
import { test } from 'node:test';

import { focusIndex } from '../src/focus-return.js';

test("the focus goes back to the element with the same id, or else the link with the same address, or else the heading, or else the same code", () => {
  const candidates = [
    { id: '', href: '/ui/claims/7', heading: false, code: '' },
    { id: 'slot-deploy', href: '', heading: false, code: '' },
    { id: 'reason', href: '/ui/claims/12', heading: false, code: '' },
    { id: '', href: '', heading: true, code: '' },
    { id: '', href: '', heading: false, code: 'round(total);' },
  ];
  assert.equal(focusIndex({ id: 'slot-deploy', href: '', heading: false, code: '' }, candidates), 1);
  assert.equal(focusIndex({ id: 'reason', href: '/ui/claims/7', heading: false, code: '' }, candidates), 2, 'the id wins');
  assert.equal(focusIndex({ id: 'gone', href: '/ui/claims/7', heading: false, code: '' }, candidates), 0);
  assert.equal(focusIndex({ id: '', href: '', heading: true, code: '' }, candidates), 3);
  assert.equal(focusIndex({ id: '', href: '', heading: false, code: 'round(total);' }, candidates), 4);
  assert.equal(focusIndex({ id: '', href: '', heading: false, code: '' }, candidates), -1, 'an empty id, address or code matches nothing');
  assert.equal(focusIndex({ id: 'gone', href: '/ui/queue', heading: false, code: '' }, candidates), -1);
});
