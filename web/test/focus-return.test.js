import assert from 'node:assert/strict';
import { test } from 'node:test';

import { focusIndex } from '../src/focus-return.js';

test("the focus goes back to the element with the same id, or else the link with the same address, or else the heading, the same code, or the control that does the same", () => {
  const candidates = [
    { id: '', href: '/ui/claims/7', heading: false, code: '', control: '' },
    { id: 'slot-deploy', href: '', heading: false, code: '', control: '' },
    { id: 'reason', href: '/ui/claims/12', heading: false, code: '', control: '' },
    { id: '', href: '', heading: true, code: '', control: '' },
    { id: '', href: '', heading: false, code: 'round(total);', control: '' },
    { id: '', href: '', heading: false, code: '', control: 'summary withdraw' },
  ];
  assert.equal(focusIndex({ id: 'slot-deploy', href: '', heading: false, code: '', control: '' }, candidates), 1);
  assert.equal(focusIndex({ id: 'reason', href: '/ui/claims/7', heading: false, code: '', control: '' }, candidates), 2, 'the id wins');
  assert.equal(focusIndex({ id: 'gone', href: '/ui/claims/7', heading: false, code: '', control: '' }, candidates), 0);
  assert.equal(focusIndex({ id: '', href: '', heading: true, code: '', control: '' }, candidates), 3);
  assert.equal(focusIndex({ id: '', href: '', heading: false, code: 'round(total);', control: '' }, candidates), 4);
  assert.equal(focusIndex({ id: '', href: '', heading: false, code: '', control: 'summary withdraw' }, candidates), 5);
  assert.equal(focusIndex({ id: '', href: '', heading: false, code: '', control: '' }, candidates), -1, 'what is empty matches nothing');
  assert.equal(focusIndex({ id: 'gone', href: '/ui/queue', heading: false, code: '', control: '' }, candidates), -1);
});
