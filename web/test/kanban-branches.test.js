// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { mayBringBaseIn } from '../src/kanban-branch-ways.js';
import { backWords, branchWords } from '../src/kanban-branches.js';
import { card, claim, item, order, run } from './kanban-sample.js';

/** @typedef {import('../src/kanban-item.js').Branch} Branch */

/** @param {Branch['apart']} apart @param {Partial<Branch>} [over] @returns {Branch} */
const branch = (apart, over = {}) => ({
  branch: { label: 'yw/round-7', title: 'yw/round-7', main: { href: '/ui/kanban/items/7', outside: false }, out: null },
  paths: 1,
  truncated: false,
  base: 'main',
  ofRun: true,
  apart,
  ...over,
});

test('a branch says what it changes and how far its base went on, once that was measured', () => {
  assert.equal(branchWords(branch(null)), '1 file');
  assert.equal(branchWords(branch({ ahead: 2, behind: 0 }, { paths: 300, truncated: true })), '300 files or more · up to date with main');
  assert.equal(branchWords(branch({ ahead: 2, behind: 1 })), '1 file · 1 commit behind main');
  assert.equal(branchWords(branch({ ahead: 2, behind: 1 }, { base: 'ma\u202ein' })), '1 file · 1 commit behind ma[U+202E]in');
});

test('a run that cannot go back as it was asked to says whether it can do that without the files', () => {
  /** @param {boolean} withoutFiles */
  const says = (withoutFiles) => backWords({ target: null, head: 'b'.repeat(40), unpublished: false, goesBack: true, withoutFiles });
  assert.match(says(true), /without the files/);
  assert.match(says(false), /by hand/);
});

test('the base is offered to be brought in where it has something the branch does not, or nobody knows', () => {
  const waiting = card({ column: 'needs_you', claim: claim({ byRun: true }), run: run({ state: 'waiting_for_person' }) });
  /** @param {Branch['apart']} apart @param {import('../src/kanban-cards.js').Card} [on] @param {import('../src/kanban-control.js').Order[]} [orders] */
  const offered = (apart, on = waiting, orders = []) => mayBringBaseIn(item({ branches: [branch(apart)] }), on, { orders });
  /** @param {Branch[]} branches */
  const among = (...branches) => mayBringBaseIn(item({ branches }), waiting, { orders: [] });
  assert.equal(offered({ ahead: 1, behind: 3 }), true);
  assert.equal(offered(null), true);
  assert.equal(offered({ ahead: 1, behind: 0 }), false);
  const elsewhere = { ofRun: false };
  assert.equal(among(branch({ ahead: 1, behind: 3 }, elsewhere), branch({ ahead: 1, behind: 0 })), false, 'only another branch is behind');
  assert.equal(among(branch({ ahead: 1, behind: 0 }, elsewhere), branch({ ahead: 1, behind: 3 })), true);
  assert.equal(among(branch({ ahead: 1, behind: 0 }, elsewhere), branch({ ahead: 1, behind: 0 }, elsewhere)), true, 'none is known to be its branch');
  assert.equal(among(), true, 'none was measured');
  assert.equal(offered({ ahead: 1, behind: 3 }, card({ ...waiting, run: run() })), false, 'its run is at work');
  const asked = order({ kind: 'bring_in_base', run: waiting.run?.run ?? null });
  assert.equal(offered(null, waiting, [asked]), false, 'its machine is asked already');
  assert.equal(offered(null, waiting, [{ ...asked, standing: 'refused' }]), true);
});
