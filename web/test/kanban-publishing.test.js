import assert from 'node:assert/strict';
import { test } from 'node:test';

import { opensIssue } from '../src/kanban-publishing.js';

test('an issue opens by itself for the severities the project publishes, or for every item', () => {
  const severe = { always: false, severities: ['S1', 'S2'] };
  assert.equal(opensIssue(severe, 'S2'), true);
  assert.equal(opensIssue(severe, 'S3'), false);
  assert.equal(opensIssue(severe, ''), false);
  assert.equal(opensIssue({ always: true, severities: [] }, ''), true);
  assert.equal(opensIssue(null, 'S1'), false, 'the project writes to no tracker');
});
