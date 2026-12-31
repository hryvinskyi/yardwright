import assert from 'node:assert/strict';
import { test } from 'node:test';

import { openControlFeed } from '../src/kanban-control-feed.js';
import { machine, order } from './kanban-sample.js';

/** @typedef {import('../src/kanban-gateway.js').ReadOutcome<import('../src/kanban-control.js').Control>} Outcome */

/** @param {readonly import('../src/kanban-control.js').Order[]} orders @param {number} [room] @returns {Outcome} */
const told = (orders, room = 2) => ({ kind: 'ok', value: { machines: [machine({ room })], orders } });

const OPEN = [order()];

/** A feed whose answers a test gives one by one, and whose timer it rings by hand. */
function watching() {
  /** @type {((outcome: Outcome) => Promise<void>)[]} */
  const asked = [];
  /** @type {{ run: () => void, ms: number } | null} */
  let waiting = null;
  const seen = { hidden: false, held: false, works: false, signedOut: 0 };
  const feed = openControlFeed({
    read: () => new Promise((resolve) => {
      asked.push(async (outcome) => {
        resolve(outcome);
        await new Promise(setImmediate);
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
    held: () => seen.held,
    works: () => seen.works,
    onChange: () => {},
    onSignedOut: () => {
      seen.signedOut += 1;
    },
  });
  return {
    feed,
    asked,
    seen,
    wait: () => waiting?.ms ?? null,
    ring: () => {
      const due = waiting;
      waiting = null;
      due?.run();
    },
    answer: async (/** @type {Outcome} */ outcome) => asked.at(-1)?.(outcome),
  };
}

test('while a request is open the machines are asked again soon, more and more seldom without news, and soon after some', async () => {
  const { feed, answer, ring, wait } = watching();
  feed.news();
  await answer(told(OPEN));
  const waits = [wait()];
  for (const room of [2, 2, 2, 2, 1, 1]) {
    ring();
    await answer(told(OPEN, room));
    waits.push(wait());
  }
  assert.deepEqual(waits, [3000, 4500, 6750, 10_000, 10_000, 3000, 4500]);
});

test('word of news has the machines asked again soon, however long nothing was new', async () => {
  const { feed, answer, ring, wait } = watching();
  feed.news();
  await answer(told(OPEN));
  ring();
  await answer(told(OPEN));
  assert.equal(wait(), 4500);
  feed.news();
  await answer(told(OPEN));
  assert.equal(wait(), 3000);
});

/** @type {[string, readonly import('../src/kanban-control.js').Order[], boolean, boolean][]} */
const GOES_ON = [
  ['nothing is open', [], false, false],
  ['a request waits', OPEN, false, true],
  ['a machine took a request', [order({ standing: 'taken' })], false, true],
  ['every request came to an end', [order({ standing: 'refused' }), order({ standing: 'lapsed' }), order({ standing: 'unheard' })], false, false],
  ['a form that chooses a machine is open', [], true, true],
];

for (const [when, orders, held, goesOn] of GOES_ON) {
  test(`the machines are ${goesOn ? 'asked again' : 'left alone'} when ${when}`, async () => {
    const { feed, answer, seen, wait } = watching();
    seen.held = held;
    feed.news();
    await answer(told(orders));
    assert.equal(wait() !== null, goesOn);
  });
}

test('while a run of the viewer is at work the machines are asked seldom, from when the board shows it until it is over', async () => {
  const { feed, asked, answer, seen, ring, wait } = watching();
  feed.news();
  await answer(told([]));
  feed.wake();
  assert.equal(wait(), null);
  seen.works = true;
  feed.wake();
  assert.equal(wait(), 10_000);
  ring();
  await answer(told([], 1));
  assert.equal(wait(), 10_000, 'after some news too');
  seen.works = false;
  ring();
  assert.equal(asked.length, 2);
});

test('a form that closed before the next read has it left out', async () => {
  const { feed, asked, answer, seen, ring } = watching();
  seen.held = true;
  feed.news();
  await answer(told([]));
  seen.held = false;
  ring();
  assert.equal(asked.length, 1);
});

test('one read is under way at a time, and word of news meanwhile is waited for until a read that began after it', async () => {
  const { feed, asked, answer } = watching();
  feed.news();
  let heard = false;
  feed.news().then((isMade) => {
    heard = isMade;
  });
  assert.equal(asked.length, 1);
  await answer(told([]));
  assert.equal(heard, false, 'the first read may not know of it yet');
  assert.equal(asked.length, 2);
  await answer(told(OPEN));
  assert.equal(heard, true);
  assert.deepEqual(feed.state().orders, OPEN);
});

test('a list newer than the call is told once one was read, without a read for it alone, and that there is none once the feed ended', async () => {
  const { feed, asked, answer, ring, wait } = watching();
  /** @type {boolean[]} */
  const heard = [];
  feed.news();
  const newer = feed.newer().then((isRead) => heard.push(isRead));
  await answer(told(OPEN));
  assert.deepEqual([heard, asked.length, wait()], [[], 1, 3000], 'that read began before');
  ring();
  await answer({ kind: 'failed' });
  assert.deepEqual([heard, wait()], [[], 4500], 'that one gave no list');
  ring();
  await answer(told(OPEN));
  await newer;
  assert.deepEqual([heard, asked.length], [[true], 3]);

  const left = feed.newer();
  ring();
  const meanwhile = feed.newer();
  feed.stop();
  await answer(told(OPEN));
  assert.deepEqual(await Promise.all([left, meanwhile, feed.newer()]), [false, false, false]);
});

test('nothing is asked while the page is hidden, and at once when it shows', async () => {
  const { feed, asked, answer, ring, seen } = watching();
  feed.news();
  await answer(told(OPEN));
  seen.hidden = true;
  ring();
  assert.equal(await feed.news(), false, 'it says that nothing was read');
  assert.equal(asked.length, 1);
  seen.hidden = false;
  feed.news();
  assert.equal(asked.length, 2);
});

test('a read that fails keeps what was read, says that it is not known now, and is made again', async () => {
  const { feed, answer, ring, wait } = watching();
  feed.news();
  await answer(told([]));
  feed.news();
  await answer({ kind: 'failed' });
  assert.equal(feed.state().status, 'failed');
  assert.equal(feed.state().machines.length, 1);
  assert.notEqual(wait(), null, 'a request may be open that is not known of');
  ring();
  await answer(told([]));
  assert.equal(feed.state().status, 'shown');
});

test('an answer after the feed was stopped changes nothing, and an ended session ends it', async () => {
  const left = watching();
  const waited = left.feed.news();
  left.feed.stop();
  await left.answer(told(OPEN));
  await waited;
  assert.equal(left.feed.state().status, 'reading');
  assert.equal(left.wait(), null);

  const signedOut = watching();
  signedOut.feed.news();
  await signedOut.answer({ kind: 'signed-out' });
  assert.equal(signedOut.seen.signedOut, 1);
  signedOut.feed.news();
  assert.equal(signedOut.asked.length, 1);
});
