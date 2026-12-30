import assert from 'node:assert/strict';
import { test } from 'node:test';

import { AT_BASE, pullAt } from '../src/kanban-start-point.js';
import { NOT_ASKED, listNote, lookAfter, parseStarts } from '../src/kanban-starts.js';
import { ContractError } from '../src/shape.js';
import { RUN } from './kanban-sample.js';
import { HEAD, answered, listed, offeredPull } from './kanban-starts-sample.js';

/** @typedef {import('../src/kanban-starts.js').OfferedPull} OfferedPull */

const own = offeredPull({ isOwn: true });
const bobs = offeredPull({ author: 'bob' });

test('what a machine says a run can begin from is read, and another shape is refused where it differs', () => {
  const pull = { pr: 'acme/widgets#12', title: 'Round the bill', author: null, branch: 'bob/round', base: 'main', head: HEAD, is_own: false, is_draft: true, is_fork: true, why_not: 'It was closed.' };
  const starts = {
    pulls: { listed: { pulls: [pull], rest: 'more' } }, branches: ['main'], all_branches: false,
    runs: [{ run: RUN, item: 42, branch: 'alice/42-round', pull: 'acme/widgets#7' }, { run: 'r-ba9876543210', item: 43, branch: 'alice/43-tax' }], all_runs: true,
  };
  assert.equal(parseStarts({ answer: null }), null);
  assert.deepEqual(parseStarts({ answer: { starts } }), {
    pulls: {
      pulls: [offeredPull({ title: 'Round the bill', author: null, isDraft: true, isFork: true, whyNot: 'It was closed.' })], rest: 'more', why: null,
    },
    branches: ['main'],
    allBranches: false,
    runs: [{ run: RUN, item: 42, branch: 'alice/42-round', pull: 'acme/widgets#7' }, { run: 'r-ba9876543210', item: 43, branch: 'alice/43-tax', pull: null }],
    allRuns: true,
  });
  assert.equal(parseStarts({ answer: { starts: { ...starts, pulls: { unread: { why: 'gh is not signed in' } } } } })?.pulls.why, 'gh is not signed in');
  /** @type {[object, string][]} */
  const broken = [
    [{ pulls: { listed: { pulls: [{ ...pull, is_fork: undefined }], rest: 'more' } } }, '$.answer.starts.pulls.listed.pulls[0].is_fork'],
    [{ pulls: { listed: { pulls: [], rest: 'some' } } }, '$.answer.starts.pulls.listed.rest'],
    [{ pulls: { hidden: {} } }, '$.answer.starts.pulls'],
  ];
  for (const [over, path] of broken) {
    assert.throws(() => parseStarts({ answer: { starts: { ...starts, ...over } } }), (error) => error instanceof ContractError && error.path === path, path);
  }
});

test('the list says that it is not whole, and an empty one says no more than is known', () => {
  const note = (/** @type {Partial<import('../src/kanban-starts.js').Look>} */ over) => listNote({ ...NOT_ASKED.list, standing: 'told', ...over });
  assert.equal(note({ pulls: [own] }), null);
  assert.match(note({ pulls: [own, bobs], rest: 'more' }) ?? '', /^Only the 2 .*are here/);
  assert.match(note({ pulls: [own], rest: 'not_looked_at' }) ?? '', /^Not every open pull request was looked at/);
  assert.equal(note({}), 'No pull request is open.');
  assert.equal(note({ sought: 'round' }), 'No open pull request fits.');
  assert.match(note({ sought: 'round', rest: 'not_looked_at' }) ?? '', /not every one was looked at/);
});

test('what came of a question is told in words, and what the machine said beside a forge that did not answer is kept', () => {
  const after = (/** @type {Parameters<typeof lookAfter>[0]} */ heard) => lookAfter(heard, { of: 'list', sought: 'round', host: 'alice-mac' });
  assert.deepEqual(after(answered({ pulls: listed([own], 'more') })).look, { sought: 'round', standing: 'told', why: null, pulls: [own], rest: 'more' });
  const refused = after(answered({ pulls: { pulls: [], rest: 'nothing', why: 'gh is not signed in' }, branches: ['main'] }));
  assert.deepEqual([refused.look.standing, refused.look.why, refused.told?.branches], ['failed', 'gh is not signed in', ['main']]);
  assert.equal(after({ kind: 'silent' }).look.why, 'alice-mac did not answer.');
  assert.match(after({ kind: 'failed' }).look.why ?? '', /could not be reached/);
  assert.equal(after({ kind: 'refused', code: 'nobody_listens', message: 'alice-mac does not listen', details: {} }).look.why, 'alice-mac does not listen');
});

test('one pull request is found only when the answer is that one', () => {
  const found = (/** @type {readonly OfferedPull[]} */ pulls) => {
    const { look } = lookAfter(answered({ pulls: listed(pulls) }), { of: 'one', sought: '12', host: 'alice-mac' });
    return [look.standing, pullAt({ ...AT_BASE, kind: 'pull', typed: '12' }, { ...NOT_ASKED, one: look })?.pr ?? null];
  };
  assert.deepEqual(found([own]), ['told', 'acme/widgets#12']);
  assert.deepEqual(found([]), ['failed', null]);
  assert.deepEqual(found([own, bobs]), ['failed', null]);
});
