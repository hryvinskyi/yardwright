// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { connection, PATIENCE_MS, SILENCE_MS } from '../src/connection.js';

/** Lets what was promised come to its end. */
const settled = () => new Promise((resolve) => {
  setImmediate(resolve);
});

/** A connection whose server, page and clock the test holds. */
function held() {
  let ms = 0;
  let next = 1;
  /** @type {Map<number, { at: number, run: () => void }>} */
  const timers = new Map();
  /** @type {((isThere: boolean) => void)[]} */
  const questions = [];
  /** @type {(() => void)[]} */
  const rereads = [];
  /** @type {string[]} */
  const said = [];
  const link = connection({
    ask: () => new Promise((resolve) => {
      questions.push(resolve);
    }),
    now: () => new Date(ms),
    timer: {
      set: (run, after) => {
        next += 1;
        timers.set(next, { at: ms + after, run });
        return next;
      },
      clear: (handle) => timers.delete(handle),
    },
    random: () => 1,
    onReopen: () => said.push('reopen'),
    onReread: () => new Promise((resolve) => {
      said.push('reread');
      rereads.push(() => resolve(null));
    }),
    onChange: (standing) => said.push(standing.link),
  });
  return {
    link,
    said,
    asked: () => questions.length,
    /** Lets time go on, timer by timer. @param {number} span */
    pass(span) {
      const end = ms + span;
      for (;;) {
        const [due] = [...timers].filter(([, { at }]) => at <= end).sort(([, a], [, b]) => a.at - b.at);
        if (due === undefined) {
          break;
        }
        const [handle, { at, run }] = due;
        timers.delete(handle);
        ms = at;
        run();
      }
      ms = end;
    },
    /** Answers the last question. @param {boolean} isThere */
    async answer(isThere) {
      questions.at(-1)?.(isThere);
      await settled();
    },
    /** Has the page read its state, as it was asked to. */
    async rereads() {
      link.read(true);
      rereads.splice(0).forEach((done) => done());
      await settled();
    },
    linkNow: () => link.standing().link,
    asOf: () => link.standing().asOf.getTime(),
  };
}

/** One that followed the work, and whose stream broke off after a second. */
function broken() {
  const page = held();
  page.link.opening();
  page.link.hears();
  page.pass(1000);
  page.link.broke();
  return page;
}

/** One whose server does not answer, four seconds after it was drawn. */
async function lost() {
  const page = broken();
  page.pass(PATIENCE_MS);
  await page.answer(false);
  return page;
}

test('a stream that comes back within the patience says nothing', () => {
  const page = broken();
  page.pass(PATIENCE_MS - 1);
  page.link.hears();
  page.pass(SILENCE_MS - 1);
  assert.equal(page.linkNow(), 'live');
  assert.equal(page.asked(), 0);
});

test('a stream that is open and brings nothing for too long is opened anew, and the server is asked when that does not help', async () => {
  const page = held();
  page.link.opening();
  page.link.hears();
  page.pass(SILENCE_MS - 1);
  page.link.hears();
  page.pass(SILENCE_MS - 1);
  assert.deepEqual(page.said, []);
  page.pass(1);
  assert.deepEqual(page.said, ['reopen']);
  page.link.opening();
  page.pass(PATIENCE_MS);
  await page.answer(false);
  assert.equal(page.linkNow(), 'lost');
  assert.equal(page.asOf(), SILENCE_MS - 1, 'the page shows the work as it was when the stream brought something last');
});

test('a stream that opens and never brings anything leaves the page quiet, and is tried again', async () => {
  const page = held();
  page.link.opening();
  page.pass(PATIENCE_MS);
  await page.answer(true);
  page.pass(SILENCE_MS - PATIENCE_MS);
  assert.deepEqual(page.said, ['quiet', 'reopen']);
});

test('a server that answers while the stream stays away leaves the page quiet, as it was when the stream broke', async () => {
  const page = broken();
  page.pass(PATIENCE_MS);
  await page.answer(true);
  assert.deepEqual(page.said, ['quiet'], 'a page that lost nothing reads nothing again');
  assert.equal(page.asOf(), 1000);
  page.link.hears();
  assert.equal(page.linkNow(), 'live');
});

test('a server that does not answer is lost, and is asked again after longer and longer waits', async () => {
  const page = await lost();
  assert.equal(page.linkNow(), 'lost');
  assert.equal(page.asOf(), 1000);
  for (const wait of [1000, 2000, 4000]) {
    const before = page.asked();
    page.pass(wait - 1);
    assert.equal(page.asked(), before);
    page.pass(1);
    assert.equal(page.asked(), before + 1);
    await page.answer(false);
  }
});

test('a page whose server is back may act once it has read its state again', async () => {
  const page = await lost();
  page.pass(1000);
  await page.answer(true);
  assert.deepEqual(page.said.slice(-2), ['reopen', 'reread']);
  assert.equal(page.linkNow(), 'lost');
  await page.rereads();
  assert.equal(page.linkNow(), 'live');
});

test('a page whose reading hangs may act when one has waited long enough', async () => {
  const page = await lost();
  page.link.heard();
  page.pass(PATIENCE_MS - 1);
  assert.equal(page.linkNow(), 'lost');
  page.pass(1);
  assert.equal(page.linkNow(), 'live');
});

test('a page whose server is back is quiet once the stream had its time to open again and did not', async () => {
  const page = await lost();
  page.pass(1000);
  await page.answer(true);
  page.link.opening();
  await page.rereads();
  page.pass(PATIENCE_MS);
  assert.equal(page.linkNow(), 'live');
  await page.answer(true);
  assert.equal(page.linkNow(), 'quiet');
  assert.equal(page.asOf(), 5000, 'the page shows the work as it read it then');
});

test('a server that goes again while the page reads is still lost, and is asked again', async () => {
  const page = await lost();
  page.link.heard();
  const before = page.asked();
  page.link.unanswered();
  await page.rereads();
  assert.equal(page.linkNow(), 'lost');
  page.pass(2000);
  assert.equal(page.asked(), before + 1);
});

test('any answer ends a loss once, and one that comes to an old question changes nothing', async () => {
  const page = await lost();
  page.pass(1000);
  page.link.heard();
  page.link.heard();
  assert.equal(page.said.filter((one) => one === 'reread').length, 1);
  await page.rereads();
  await page.answer(false);
  assert.equal(page.linkNow(), 'live');
});

test('a stream that opens ends a loss, and is not opened another time', async () => {
  const page = await lost();
  page.link.hears();
  await page.rereads();
  assert.equal(page.linkNow(), 'live');
  assert.ok(!page.said.includes('reopen'));
});

test('a request without an answer has the server asked at once, and again before it is called lost', async () => {
  const page = held();
  page.link.hears();
  page.pass(1000);
  page.link.unanswered();
  assert.equal(page.asked(), 1, 'though the stream seems open');
  await page.answer(false);
  assert.equal(page.linkNow(), 'live', 'what comes back within the patience is no loss');
  page.pass(PATIENCE_MS);
  assert.equal(page.asked(), 2);
  await page.answer(false);
  assert.equal(page.linkNow(), 'lost');
  assert.equal(page.asOf(), 1000, 'nobody knows what a stream told that only seemed open');
});

test('a stream that opens while the server is asked for a request without an answer does not end the question', async () => {
  const page = held();
  page.link.opening();
  page.link.unanswered();
  page.link.hears();
  await page.answer(false);
  page.pass(PATIENCE_MS);
  await page.answer(false);
  assert.equal(page.linkNow(), 'lost');
});

test('a page out of sight asks nothing, and has the whole patience again once it shows', async () => {
  const page = broken();
  page.pass(PATIENCE_MS - 1);
  page.link.rests();
  page.pass(600_000);
  assert.equal(page.asked(), 0);
  assert.deepEqual(page.said, []);
  page.link.opening();
  page.pass(PATIENCE_MS - 1);
  assert.equal(page.asked(), 0);
  page.pass(1);
  assert.equal(page.asked(), 1);
});

test('a page that was lost when it went out of sight asks at once when it shows', async () => {
  const page = await lost();
  page.link.rests();
  const before = page.asked();
  page.link.opening();
  assert.equal(page.asked(), before + 1);
});

test('a quiet page that a person has read again shows the work as of that read', async () => {
  const page = broken();
  page.pass(PATIENCE_MS);
  await page.answer(true);
  page.pass(7000);
  page.link.again();
  assert.equal(page.said.at(-1), 'reread');
  assert.equal(page.asOf(), 1000, 'nothing was read yet');
  await page.rereads();
  assert.equal(page.asOf(), 11_000);
  assert.equal(page.linkNow(), 'quiet');
});

test('a page whose state could not be read stands still until it is, though it follows the work', () => {
  const page = held();
  page.link.hears();
  page.pass(2000);
  page.link.read(true);
  page.pass(2000);
  page.link.read(false);
  assert.equal(page.linkNow(), 'quiet');
  assert.equal(page.asOf(), 2000);
  page.link.read(true);
  assert.equal(page.linkNow(), 'live');
});

test('nothing is asked or said once the session is over', async () => {
  const page = await lost();
  page.link.over();
  assert.equal(page.linkNow(), 'live', 'the notice of the session says enough');
  page.link.unanswered();
  page.link.opening();
  page.link.broke();
  const before = page.asked();
  page.pass(600_000);
  assert.equal(page.asked(), before);
});
