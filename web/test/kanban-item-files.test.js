import assert from 'node:assert/strict';
import { test } from 'node:test';

import { filesIn } from '../src/files-place.js';
import { filesOfItem } from '../src/kanban-item-files.js';
import { MAC, billing, item, itemRun } from './kanban-sample.js';

const search = { label: 'search', full: 'api:search', href: '/ui/areas/api:search' };
const cart = { label: 'cart', full: 'web:cart', href: '/ui/areas/web:cart' };

test('who writes of an item is offered the files of the repositories of its areas, near the run they started last', () => {
  const theirs = itemRun({ run: 'r-theirs', mine: false, machine: { id: '00000000000000000000000000000b0b', host: 'bob-desk' } });
  const older = itemRun({ run: 'r-older', machine: { id: '00000000000000000000000000000a12', host: 'alice-studio' } });
  const own = itemRun({ run: 'r-own', machine: MAC });
  assert.deepEqual(filesOfItem(item({ areas: [billing, search, cart], runs: [theirs, own, older] })), filesIn(['api', 'web'], MAC.id));
  assert.deepEqual(filesOfItem(item({ runs: [theirs] })), filesIn([], null));
});
