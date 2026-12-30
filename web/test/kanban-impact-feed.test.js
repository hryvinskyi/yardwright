// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { parseImpact } from '../src/kanban-impact.js';
import { openImpact } from '../src/kanban-impact-feed.js';
import { settle } from './kanban-harness.js';
import { HEAD, answer, compared } from './kanban-impact-sample.js';

/** @typedef {import('../src/kanban-gateway.js').ReadOutcome<import('../src/kanban-impact.js').Impact>} Outcome */

const OLDER = 'beef'.repeat(10);

/** An answer about one revision. @param {string} revision @returns {Outcome} */
const about = (revision) => ({ kind: 'ok', value: parseImpact(answer({ compared: compared({ revision }) })) });

/** A feed whose reads the test answers. */
function reading() {
  /** @type {{ revisions: readonly string[], tell: (outcome: Outcome) => void }[]} */
  const reads = [];
  /** What was shown after each answer: how the read went, and the revision in sight. @type {string[]} */
  const seen = [];
  const feed = openImpact({
    read: (revisions) => new Promise((tell) => reads.push({ revisions, tell })),
    onChange: ({ status, value }) => {
      const told = value?.state === 'told' ? value.branches[0]?.told : undefined;
      seen.push(`${status} ${told?.state === 'compared' ? told.revision.slice(0, 4) : 'nothing'}`);
    },
  });
  return { feed, reads, seen };
}

test('an answer that comes late never replaces a newer one', async () => {
  const { feed, reads, seen } = reading();
  feed.start();
  feed.choose([OLDER]);
  reads[1]?.tell(about(OLDER));
  await settle();
  reads[0]?.tell(about(HEAD));
  await settle();
  assert.equal(seen.at(-1), 'shown beef');
});

test('it is read once when it comes into view, and after that only when a person asks', async () => {
  const { feed, reads } = reading();
  feed.start();
  reads[0]?.tell(about(HEAD));
  await settle();
  feed.start();
  assert.equal(reads.length, 1);
  feed.again();
  assert.equal(reads.length, 2);
});

test('a choice that could not be read leaves what is shown, and is what is tried again', async () => {
  const { feed, reads, seen } = reading();
  feed.start();
  reads[0]?.tell(about(HEAD));
  await settle();
  feed.choose([OLDER]);
  reads[1]?.tell({ kind: 'failed' });
  await settle();
  assert.equal(seen.at(-1), 'failed c0de');
  feed.again();
  reads[2]?.tell(about(OLDER));
  await settle();
  assert.deepEqual([reads.map(({ revisions }) => revisions), seen.at(-1)], [[[], [OLDER], [OLDER]], 'shown beef']);
});
