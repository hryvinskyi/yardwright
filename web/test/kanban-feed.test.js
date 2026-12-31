import assert from 'node:assert/strict';
import { test } from 'node:test';

import { openFeed } from '../src/kanban-feed.js';
import { NO_WISH } from '../src/kanban-wishes.js';
import { stepsOf } from './kanban-sample.js';

/** @typedef {import('../src/kanban-feed.js').Side} Side */
/** @typedef {import('../src/kanban-steps.js').StepPage} StepPage */

const said = (/** @type {number} */ count) => stepsOf(...Array.from({ length: count }, () => ({ kind: 'said', text: { start: 'Hi', leftOut: 0, end: '' } })));

/** A page of the steps numbered `from` to `to`. @param {number} from @param {number} to @param {Partial<StepPage>} [over] */
const page = (from, to, over = {}) => ({
  kind: /** @type {const} */ ('ok'),
  value: { steps: said(to).slice(from - 1), more: false, helpers: [], ended: false, full: false, removed: false, words: null, changed: null, ...over },
});

/**
 * A feed whose answers a test gives one by one, and whose timer it rings by hand.
 */
function watching() {
  /** @type {{ side: Side, answer: (outcome: import('../src/kanban-gateway.js').ReadOutcome<StepPage>) => Promise<void> }[]} */
  const asked = [];
  /** @type {{ run: () => void, ms: number } | null} */
  let waiting = null;
  const seen = { hidden: false, signedOut: 0, changed: () => {} };
  const feed = openFeed({
    read: (_, side) => new Promise((resolve) => {
      asked.push({
        side,
        answer: async (outcome) => {
          resolve(outcome);
          await new Promise(setImmediate);
        },
      });
    }),
    timer: {
      set: (run, ms) => {
        waiting = { run, ms };
        return waiting;
      },
      clear: (handle) => {
        waiting = waiting === handle ? null : waiting;
      },
    },
    hidden: () => seen.hidden,
    onChange: () => seen.changed(),
    onSignedOut: () => {
      seen.signedOut += 1;
    },
  }, { run: 'r-0123456789ab', helper: null });
  const latest = () => {
    const last = asked.at(-1);
    assert.ok(last !== undefined);
    return last;
  };
  return {
    feed,
    asked,
    seen,
    latest,
    wait: () => waiting?.ms ?? null,
    ring: () => {
      const due = waiting;
      waiting = null;
      due?.run();
    },
    numbers: () => feed.state().steps.map(({ seq }) => seq),
  };
}

test('the latest steps are read first, new ones after them, and older ones when asked for', async () => {
  const { feed, asked, latest, ring, numbers } = watching();
  assert.deepEqual(latest().side, {});
  await latest().answer(page(8, 9, { more: true }));
  assert.equal(feed.state().older, true);

  feed.readOlder();
  feed.readOlder();
  assert.equal(asked.length, 2, 'older steps are asked for once at a time');
  assert.deepEqual(latest().side, { before: 8 });
  ring();
  assert.deepEqual(latest().side, { after: 9 });
  await latest().answer(page(10, 10));
  assert.equal(feed.state().older, true, 'new steps say nothing of older ones');
  await asked[1]?.answer(page(5, 7, { more: true }));
  assert.equal(feed.state().older, true);
  feed.readOlder();
  await latest().answer(page(1, 4));
  assert.deepEqual(numbers(), [1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
  assert.equal(feed.state().older, false);
});

test('news is asked for soon, more and more seldom while there is none, and at once while there is more', async () => {
  const { latest, ring, wait } = watching();
  await latest().answer(page(1, 1));
  /** @type {(number | null)[]} */
  const waits = [wait()];
  for (const answer of [page(2, 1), page(2, 1), page(2, 1), page(2, 1), page(2, 1), page(2, 2, { more: true }), page(3, 3)]) {
    ring();
    await latest().answer(answer);
    waits.push(wait());
  }
  assert.deepEqual(waits, [2000, 3000, 4500, 6750, 10_000, 10_000, 0, 2000]);
});

test('word of news has it read at once, also after a read that is under way, and soon again', async () => {
  const { feed, asked, latest, ring, wait } = watching();
  await latest().answer(page(1, 1));
  ring();
  await latest().answer(page(2, 1));
  assert.equal(wait(), 3000);
  feed.news();
  feed.news();
  assert.equal(asked.length, 3);
  await latest().answer(page(2, 1));
  assert.equal(asked.length, 4);
  await latest().answer(page(2, 1));
  assert.equal(wait(), 4500);
});

test('what the agent has not heard yet shows and goes though no step came with it', async () => {
  const { feed, latest, ring } = watching();
  const words = { key: 'w-1', text: 'Keep it', saidAt: new Date(0), taken: false, pictures: [], wish: NO_WISH, forReviewer: null, back: null, picturesNotTaken: false };
  await latest().answer(page(1, 1));
  for (const now of [words, { ...words, taken: true }, null]) {
    ring();
    await latest().answer(page(2, 1, { words: now }));
    assert.deepEqual(feed.state().words, now);
  }
});

test('who asked for news is told once a read that began after it has ended, and also when none will', async () => {
  const { feed, asked, latest, seen } = watching();
  /** @type {string[]} */
  const told = [];
  const ask = (/** @type {string} */ name) => void feed.news().then(() => told.push(name));
  ask('first');
  await latest().answer(page(1, 1));
  assert.deepEqual([asked.length, told], [2, []], 'the read under way began before');
  await latest().answer(page(2, 1));
  assert.deepEqual(told, ['first']);

  seen.hidden = true;
  ask('hidden');
  await new Promise(setImmediate);
  seen.hidden = false;
  ask('signed out');
  await latest().answer({ kind: 'signed-out' });
  assert.deepEqual(told, ['first', 'hidden', 'signed out']);
});

test('the end of a helper shows when no step came with it', async () => {
  const { feed, latest, ring } = watching();
  const helper = { helper: 'h-1', role: 'Explore', title: 'Find the rounding', left: false };
  await latest().answer(page(1, 1, { helpers: [{ ...helper, end: null }] }));
  ring();
  await latest().answer(page(2, 1, { helpers: [{ ...helper, end: 'done' }] }));
  assert.equal(feed.state().helpers[0]?.end, 'done');
});

test('a run that is over is read until its last steps are in, and then no more before there is news of it', async () => {
  const { feed, asked, latest, ring, wait, numbers } = watching();
  await latest().answer(page(1, 1));
  /** @type {(number | null)[]} */
  const waits = [];
  const over = { ended: true };
  for (const answer of [page(2, 1), page(2, 1), page(2, 1, over), page(2, 1, over), page(2, 3, over), page(4, 3, over), page(4, 3, over), page(4, 3, over), page(4, 3, over)]) {
    ring();
    await latest().answer(answer);
    waits.push(wait());
  }
  assert.deepEqual(waits, [3000, 4500, 2000, 3000, 2000, 3000, 4500, 6750, null]);
  assert.deepEqual(numbers(), [1, 2, 3]);
  feed.news();
  assert.equal(asked.length, 11);
});

test('nothing is asked while the page is hidden, and at once when it shows', async () => {
  const { feed, asked, latest, ring, seen } = watching();
  await latest().answer(page(1, 1));
  seen.hidden = true;
  ring();
  assert.equal(asked.length, 1);
  seen.hidden = false;
  feed.news();
  assert.equal(asked.length, 2);
});

test('a read that fails keeps what was read and is made again', async () => {
  const { feed, latest, ring, wait, numbers } = watching();
  await latest().answer(page(1, 2));
  ring();
  await latest().answer({ kind: 'failed' });
  assert.equal(feed.state().status, 'failed');
  assert.deepEqual(numbers(), [1, 2]);
  assert.equal(wait(), 10_000);
  ring();
  await latest().answer(page(3, 2));
  assert.equal(feed.state().status, 'shown');
});

/** The fault that `act` leaves to the page. @param {() => Promise<void>} act */
async function faultOf(act) {
  const others = process.listeners('unhandledRejection');
  process.removeAllListeners('unhandledRejection');
  try {
    const fault = new Promise((resolve) => {
      process.once('unhandledRejection', resolve);
    });
    await act();
    return await fault;
  } finally {
    others.forEach((listener) => process.on('unhandledRejection', listener));
  }
}

test('a page that failed to show what was read is a fault of its own, and what comes next is read', async () => {
  const { feed, asked, seen, latest, numbers } = watching();
  const broken = new Error('not drawn');
  seen.changed = () => {
    throw broken;
  };
  assert.equal(await faultOf(() => latest().answer(page(1, 1))), broken);
  seen.changed = () => {};
  feed.news();
  assert.equal(asked.length, 2);
  await latest().answer(page(2, 2));
  assert.deepEqual(numbers(), [1, 2]);
});

test('steps that were removed meanwhile are no longer shown', async () => {
  const { feed, latest, ring, numbers } = watching();
  await latest().answer(page(2, 2, { more: true }));
  ring();
  await latest().answer(page(3, 2, { removed: true, ended: true }));
  assert.deepEqual(numbers(), []);
  assert.equal(feed.state().older, false);
});

test('an answer that comes after the feed was stopped, or about a run nobody may see, ends it', async () => {
  const left = watching();
  left.feed.stop();
  await left.latest().answer(page(1, 1));
  assert.deepEqual(left.numbers(), []);
  assert.equal(left.wait(), null);

  const missing = watching();
  await missing.latest().answer({ kind: 'missing' });
  missing.feed.news();
  assert.equal(missing.feed.state().status, 'missing');
  assert.equal(missing.asked.length, 1);

  const signedOut = watching();
  await signedOut.latest().answer({ kind: 'signed-out' });
  assert.equal(signedOut.seen.signedOut, 1);
  assert.equal(signedOut.wait(), null);
});
