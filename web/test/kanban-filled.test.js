import assert from 'node:assert/strict';
import { test } from 'node:test';

import { touched } from '../src/kanban-filled.js';

test('an edit closed unsent keeps what the person changed, and nothing of the fields they left alone', () => {
  const fields = { title: 'Round the totals', summary: 'Half up.\n', priority: 2, severity: 'S2', module: null, environment: null, workType: 'code' };
  assert.deepEqual(
    touched([
      ['title', 'Round the totals'], ['summary', 'Half down.'], ['priority', '2'], ['severity', ''], ['module', ''], ['work_type', 'code'], ['reason', ''],
    ], fields),
    [['summary', 'Half down.'], ['severity', '']],
  );
  assert.deepEqual(touched([['title', 'Round the totals'], ['reason', 'Clearer']], fields), [['reason', 'Clearer']]);
});
