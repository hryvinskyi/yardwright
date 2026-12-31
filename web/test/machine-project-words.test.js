// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { baseSaid, savedSaid } from '../src/machine-project-words.js';
import { standing } from './machine-project-sample.js';

/** What the page tells of the base that a machine names so. @param {object} base */
const said = (base) => {
  const read = standing({ base }).base;
  assert.ok(read !== null);
  return baseSaid(read);
};

test('settings without a base say why, and the line to write unless runs begin all the same', () => {
  for (const [why, begins, reason, write] of /** @type {const} */ ([
    [{ unknown: 'origin' }, 'origin/main', /^This clone does not say which branch of origin .* Runs will begin from origin\/main, if the remote has that branch\./u, null],
    [{ unknown: 'upstream' }, undefined, /^This clone does not say which branch of upstream .* No run can begin .* Save this first/u, 'base = "upstream/<branch>"'],
    [{ not_shown: 'upstream' }, undefined, /^The first branch of upstream has a name .* No run can begin/u, 'base = "upstream/<branch>"'],
    [{ any_of: ['mirror', 'upstream'] }, undefined, /^None of the remotes mirror, upstream is called origin\. No run can begin/u, 'base = "<remote>/<branch>"'],
    ['no_remote', undefined, /^The repository has no remote.* No run can begin/u, 'base = "<branch>"'],
  ])) {
    const told = said({ unsaid: { why, begins } });
    assert.match(told.says, reason);
    assert.equal(told.write, write);
    const saved = savedSaid(standing({ base: { unsaid: { why, begins } } }));
    assert.equal(saved.write, write);
    assert.match(saved.says, write === null ? /^Saved\. The runs that begin next/u : /^Saved\. No run can begin/u);
  }
});
