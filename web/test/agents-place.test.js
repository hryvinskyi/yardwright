import assert from 'node:assert/strict';
import { test } from 'node:test';

import { FIRST, addressOf, narrows, placeOf, runsOn } from '../src/agents-place.js';
import { listPath } from '../src/run-list.js';

/** @typedef {import('../src/agents-place.js').Place} Place */

const at = (/** @type {string} */ path) => placeOf(new URL(path, 'https://yw.example.com').href);

/** @type {readonly [string, Place][]} */
const PLACES = [
  ['/ui/agents', FIRST],
  ['/ui/agents?view=runs', { ...FIRST, view: 'runs' }],
  ['/ui/agents?view=runs&whose=all&show=waits&sort=name&q=refund+%232', { ...FIRST, view: 'runs', whose: 'all', show: 'waits', sort: 'name', q: 'refund #2' }],
  ['/ui/agents?view=runs&machine=0a11&show=over', { ...FIRST, view: 'runs', machine: '0a11', show: 'over' }],
];

test('an address says what the page shows and no more, and shows the same again', () => {
  for (const [path, place] of PLACES) {
    assert.deepEqual(at(path), place);
    assert.equal(addressOf(place), path);
  }
});

test('what an address says in no known way reads as if it said nothing', () => {
  assert.deepEqual(at('/ui/agents?view=table&whose=bob&show=lost&sort=size'), FIRST);
});

test('the list is asked for what its address says, as many runs as are shown', () => {
  assert.equal(listPath({ place: { ...FIRST, view: 'runs' }, limit: 50 }), '/runs?limit=50');
  assert.equal(listPath({ place: { ...FIRST, view: 'runs', whose: 'all', q: ' refund ' }, limit: 100 }), '/runs?whose=all&q=refund&limit=100');
});

test('only what leaves runs out narrows the list', () => {
  assert.equal(narrows({ ...FIRST, whose: 'all', sort: 'name', q: ' ' }), false);
  assert.equal(narrows({ ...FIRST, show: 'over' }), true);
  assert.equal(narrows({ ...FIRST, q: 'refund' }), true);
  assert.equal(narrows(at(runsOn('0a11'))), true);
});
