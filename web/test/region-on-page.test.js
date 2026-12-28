import assert from 'node:assert/strict';
import { test } from 'node:test';

import { carriedState } from '../src/region-on-page.js';

test('a swap carries the rail state the scripts set and the open details, and nothing else', () => {
  assert.deepEqual(
    carriedState({
      attrs: { 'data-collapsible': 'true', 'data-open': 'true', 'data-region': 'rail', class: 'rail' },
      openDetails: ['slot-deploy', '', 'slot-deploy', 'slot-review'],
    }),
    { attrs: { 'data-collapsible': 'true', 'data-open': 'true' }, openDetails: ['slot-deploy', 'slot-review'] },
  );
});

test('an attribute the old region lacks is carried as absent, so the new region loses it too', () => {
  assert.deepEqual(carriedState({ attrs: { 'data-collapsible': 'true' }, openDetails: [] }), {
    attrs: { 'data-collapsible': 'true', 'data-open': null },
    openDetails: [],
  });
  assert.deepEqual(carriedState({ attrs: {}, openDetails: [] }), {
    attrs: { 'data-collapsible': null, 'data-open': null },
    openDetails: [],
  });
});
