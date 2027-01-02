// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { progressOf } from '../src/candidate-asked.js';
import { candidateDesk } from '../src/candidate-desk.js';
import { record } from '../src/shape.js';
import { C, candidateOf, here, kept, process, report } from './candidate-sample.js';
import { settle } from './kanban-harness.js';
import { machine } from './kanban-sample.js';
import { bell } from './machine-by-hand.js';

/** @typedef {import('../src/candidate-answers.js').CandidateAnswer} CandidateAnswer */
/** @typedef {import('../src/candidate-answers.js').Here} Here */
/** @typedef {import('../src/kanban-control.js').Machine} Machine */

/** How long the page waits before it looks at the answer to an ask, and before it asks again. */
const [READS, LOOKS] = [500, 5000];

const MAC = machine({ listener: 'mac', host: 'bob-mac', keepsCandidates: true });
const TWIN = machine({ listener: 'twin', host: 'bob-mac', keepsCandidates: true });

const AT_WORK = here({ kept: [kept({ standing: 'checking' })], processes: [process()] });

/** What a machine says to each thing that it is asked; `null` while it says nothing, `silent` once it is too late. @typedef {(listener: string, want: Record<string, unknown>) => CandidateAnswer | null | 'silent'} Says */

/**
 * A desk over machines that a test answers for.
 * @param {{ machines?: readonly Machine[], says?: Says }} [given]
 */
async function desk({ machines = [MAC], says = () => ({ kind: 'here', here: here() }) } = {}) {
  /** @type {{ listener: string, want: Record<string, unknown> }[]} */
  const sent = [];
  /** `refuses` is the code with which the server passes nothing on. */
  const now = { machines, says, refuses: /** @type {string | null} */ (null), isHidden: false, controls: 0, keys: 0, read: 0, published: /** @type {readonly string[]} */ ([]), sought: /** @type {(readonly string[])[]} */ ([]) };
  const clock = bell();
  const one = candidateDesk({
    control: async () => {
      now.controls += 1;
      return { kind: 'ok', value: { machines: now.machines, orders: [] } };
    },
    send: async ({ path, body }) => {
      if (now.refuses !== null) {
        return { kind: 'refused', code: now.refuses, message: 'It cannot be.', details: {} };
      }
      sent.push({ listener: path.split('/')[2] ?? '', want: record(body?.candidates, '$') });
      return { kind: 'ok', body: { ask: sent.length } };
    },
    read: async (listener, ask) => {
      const answer = now.says(listener, sent[ask - 1]?.want ?? {});
      return answer === 'silent' ? { kind: 'missing' } : { kind: 'ok', value: answer };
    },
    published: async (among) => {
      now.sought.push(among);
      return { kind: 'ok', value: among.filter((one) => now.published.includes(one)) };
    },
    newKey: () => {
      now.keys += 1;
      return `key-${now.keys}`;
    },
    timer: clock.timer,
    hidden: () => now.isHidden,
    onChange: () => {},
    onSignedOut: () => {},
  });
  one.see();
  await settle();
  return {
    one,
    now,
    waits: clock.waits,
    /** Lets the time pass until the next is due. */
    ring: clock.ring,
    /** What was asked since this was read last: of whom, what, and under which key. */
    asks: () => {
      const since = sent.slice(now.read);
      now.read = sent.length;
      return since.map(({ listener, want }) => [listener, want.do, ...(want.key === undefined ? [] : [want.key])]);
    },
    /** Everything that was asked, in order. */
    wants: () => sent.map(({ want }) => want),
    /** The id of the only place. */
    id: () => one.state().places[0]?.id ?? '',
  };
}

/** The row that is pressed in. */
const ROW = { id: C, scenario: 'release' };

/** Answers that somebody who only looks is told `there`, and `word` to anything else. @param {Here} there @param {CandidateAnswer | null | 'silent'} word @returns {Says} */
const saying = (there, word) => (_, want) => (want.do === 'look' ? { kind: 'here', here: there } : word);

test('while nothing goes on a place is asked once, and again only when the page is seen again', async () => {
  const at = await desk();
  assert.deepEqual([at.asks(), at.waits()], [[['mac', 'look']], [READS]]);
  await at.ring();
  assert.deepEqual([at.waits(), at.now.controls], [[], 1]);
  at.one.see();
  await settle();
  assert.deepEqual([at.asks(), at.now.controls], [[['mac', 'look']], 2]);
});

test('while something is at work the next look is 5 seconds after the answer, and never beside another one', async () => {
  const at = await desk({ says: () => null });
  await at.ring();
  at.one.see();
  await settle();
  assert.deepEqual([at.asks(), at.waits()], [[['mac', 'look']], [READS]]);
  at.now.says = () => ({ kind: 'here', here: AT_WORK });
  await at.ring();
  // Whoever came back meanwhile is told what stands now, and not what the look under way found.
  assert.deepEqual([at.asks(), at.waits()], [[['mac', 'look']], [READS]]);
  await at.ring();
  assert.deepEqual([at.asks(), at.waits()], [[], [LOOKS]]);
  await at.ring();
  assert.deepEqual([at.asks(), at.waits()], [[['mac', 'look']], [READS]]);
});

test('a hidden page asks nothing', async () => {
  const at = await desk({ says: () => ({ kind: 'here', here: AT_WORK }) });
  await at.ring();
  at.asks();
  at.now.isHidden = true;
  await at.ring();
  at.one.see();
  await settle();
  assert.deepEqual([at.asks(), at.waits(), at.now.controls], [[], [], 1]);
});

test('an ask that got no answer keeps its key, which the next look finds or a second press sends, and after a refusal the key is new', async () => {
  const at = await desk({ says: saying(here({ kept: [kept()] }), 'silent') });
  await at.ring();
  at.asks();
  at.one.press(at.id(), ROW, { do: 'propose' });
  await settle();
  assert.deepEqual(at.asks(), [['mac', 'propose', 'key-1']]);
  await at.ring();
  assert.equal(at.one.state().asks[0]?.standing, 'silent');
  // It is looked at once whether the machine heard of it all the same.
  assert.deepEqual(at.asks(), [['mac', 'look']]);
  await at.ring();
  assert.deepEqual(at.waits(), [LOOKS]);

  at.now.says = saying(here({ kept: [kept()] }), { kind: 'refused', why: { is: 'runs' } });
  at.one.repeat(at.one.state().asks[0]?.id ?? '');
  await settle();
  assert.deepEqual(at.asks(), [['mac', 'propose', 'key-1']]);
  await at.ring();
  assert.deepEqual(at.one.state().asks.map(({ standing, why }) => [standing, why]), [['refused', 'Something is at work on the candidates there. Wait for its end.']]);

  at.now.says = saying(here({ kept: [kept()], processes: [process({ key: 'key-2', kind: 'propose' })] }), 'silent');
  at.one.press(at.id(), ROW, { do: 'propose' });
  await settle();
  assert.deepEqual(at.asks().at(-1), ['mac', 'propose', 'key-2']);
  await at.ring();
  await at.ring();
  assert.deepEqual(at.one.state().asks.map(({ isSettled }) => isSettled), [true]);
});

test('a check that got no answer keeps its key while it is the same check, and has a new one once anything in it is another', async () => {
  const at = await desk({ says: saying(here(), 'silent') });
  await at.ring();
  at.asks();
  const keys = [];
  for (const branches of [['taxes', 'totals'], ['taxes', 'totals'], ['totals', 'taxes']]) {
    at.one.check(at.id(), { scenario: 'release', changes: { branches } });
    await settle();
    keys.push(...at.asks());
    await at.ring();
    await at.ring();
    at.asks();
  }
  assert.deepEqual(keys, [['mac', 'check', 'key-1'], ['mac', 'check', 'key-1'], ['mac', 'check', 'key-2']]);
});

test('a name that the server takes for no branch is told of in the words of the page, and as a fault of the names', async () => {
  const at = await desk();
  await at.ring();
  at.now.refuses = 'invalid_request';
  const sent = at.one.check(at.id(), { scenario: 'release', changes: { branches: ['-totals'] } });
  await settle();
  const progress = progressOf(at.one.state().asks.find(({ id }) => id === sent), { standing: 'told', listens: true, host: 'bob-mac' });
  assert.deepEqual(progress, { is: 'refused', why: 'One of these names is no name of a branch.', isOfNames: true });
});

test('a check that got no answer from a checkout that left is sent under its key to the one that was started there again', async () => {
  const at = await desk({ says: saying(here(), 'silent') });
  await at.ring();
  const check = () => at.one.check(at.id(), { scenario: 'release', changes: { branches: ['totals'] } });
  const sent = check();
  await settle();
  at.now.says = () => 'silent';
  at.now.machines = [];
  await at.ring();
  await at.ring();
  check();
  await settle();
  const [place] = at.one.state().places;
  assert.ok(place !== undefined);
  assert.deepEqual(progressOf(at.one.state().asks.find(({ id }) => id === sent), place), {
    is: 'unknown', why: 'It is not known whether bob-mac began it, and no checkout listens there now. Once one does, send it again as it is: it is begun once.',
  });
  at.asks();
  at.now.machines = [TWIN];
  at.now.says = saying(here(), { kind: 'began' });
  check();
  await settle();
  await at.ring();
  assert.deepEqual(at.asks(), [['twin', 'look'], ['twin', 'check', 'key-1']]);
});

test('what was begun is looked at once, and not only when the next look is due', async () => {
  const at = await desk({ says: saying(here({ kept: [kept()] }), { kind: 'began' }) });
  await at.ring();
  at.asks();
  at.one.press(at.id(), ROW, { do: 'propose' });
  await settle();
  await at.ring();
  assert.deepEqual(at.asks(), [['mac', 'propose', 'key-1'], ['mac', 'look']]);
});

test('what is on its way is not asked for a second time', async () => {
  const at = await desk({ says: saying(here({ kept: [kept()] }), { kind: 'began' }) });
  await at.ring();
  at.asks();
  const publish = () => at.one.press(at.id(), ROW, { do: 'publish', proposal: 7 });
  const sent = publish();
  assert.equal(publish(), sent);
  await settle();
  await at.ring();
  assert.equal(publish(), sent);
  await settle();
  assert.deepEqual(at.asks(), [['mac', 'publish', 'key-1'], ['mac', 'look']]);
});

test('what a machine had begun before it answered no more is sent again under its key by the next press', async () => {
  const at = await desk({ says: saying(here({ kept: [kept()] }), { kind: 'began' }) });
  await at.ring();
  const publish = () => at.one.press(at.id(), ROW, { do: 'publish', proposal: 7 });
  const sent = publish();
  at.now.says = (_, want) => (want.do === 'look' ? 'silent' : { kind: 'began' });
  await settle();
  await at.ring();
  await at.ring();
  assert.deepEqual(at.one.state().places.map(({ standing }) => standing), ['silent']);
  at.asks();
  assert.equal(publish(), sent);
  await settle();
  assert.deepEqual(at.asks(), [['mac', 'publish', 'key-1']]);
});

test('what a machine had begun is not known to be refused when it is sent again and nobody hears of it', async () => {
  const at = await desk({ says: saying(here({ kept: [kept()] }), { kind: 'began' }) });
  await at.ring();
  const publish = () => at.one.press(at.id(), ROW, { do: 'publish', proposal: 7 });
  publish();
  at.now.says = (_, want) => (want.do === 'look' ? 'silent' : { kind: 'began' });
  await settle();
  await at.ring();
  await at.ring();
  at.now.refuses = 'nobody_listens';
  publish();
  await settle();
  assert.deepEqual(at.one.state().asks.map(({ standing }) => standing), ['silent']);
  at.now.refuses = null;
  at.now.machines = [];
  at.one.see();
  await settle();
  publish();
  await settle();
  assert.deepEqual(at.one.state().asks.map(({ standing, want }) => [standing, want.key]), [['silent', 'key-1']]);
});

test('once a proposal was on the page, nothing is left of the press that made it, whenever its machine told of it', async () => {
  const at = await desk({ says: saying(here({ kept: [kept()] }), { kind: 'began' }) });
  await at.ring();
  at.one.press(at.id(), ROW, { do: 'propose' });
  await settle();
  at.one.proposalsAre([{ candidate: C, place: 'open' }]);
  await at.ring();
  await at.ring();
  at.one.proposalsAre([{ candidate: C, place: 'closed' }]);
  assert.deepEqual(at.one.state().asks, []);
});

test('a candidate that was published before the proposals which the page shows is known to be, and is asked about once', async () => {
  const [old, other] = [candidateOf('a'), candidateOf('b')];
  const at = await desk({ says: () => ({ kind: 'here', here: { ...AT_WORK, kept: [kept(), kept({ candidate: old }), kept({ candidate: other })] } }) });
  at.one.proposalsAre([{ candidate: C, place: 'open' }, { candidate: old, place: 'closed' }]);
  at.now.published = [old];
  await at.ring();
  await at.ring();
  await at.ring();
  assert.deepEqual([at.now.sought, [...at.one.state().proposals]], [[[old, other]], [[old, 'published'], [C, 'open']]]);
  at.one.see();
  await settle();
  await at.ring();
  assert.deepEqual(at.now.sought.at(-1), [other]);
});

test('a check that may not have been heard of is waited for no more once its form is closed', async () => {
  const at = await desk({ says: saying(here(), 'silent') });
  await at.ring();
  at.one.check(at.id(), { scenario: 'release', changes: { branches: ['totals'] } });
  await settle();
  await at.ring();
  at.one.leaveCheck();
  await at.ring();
  assert.deepEqual([at.one.state().asks, at.waits()], [[], []]);
});

test('a machine is asked about the candidate that the page is about, and at once where it did not tell of it', async () => {
  const at = await desk();
  await at.ring();
  at.one.about(C);
  await settle();
  assert.deepEqual(at.wants(), [{ do: 'look' }, { do: 'look', candidate: C }]);
  at.now.says = saying(here({ kept: [kept()] }), 'silent');
  await at.ring();
  at.one.about(null);
  at.one.about(C);
  await settle();
  assert.deepEqual(at.wants().length, 2);
});

test('two checkouts of one place are asked once each and then one of them, and the other takes over when that one leaves', async () => {
  const at = await desk({ machines: [MAC, TWIN], says: () => ({ kind: 'here', here: AT_WORK }) });
  assert.deepEqual(at.asks(), [['mac', 'look'], ['twin', 'look']]);
  await at.ring();
  assert.deepEqual([at.one.state().places.length, at.waits()], [1, [LOOKS]]);
  await at.ring();
  assert.deepEqual(at.asks(), [['mac', 'look']]);
  at.now.machines = [TWIN];
  at.now.says = (listener) => (listener === 'mac' ? 'silent' : { kind: 'here', here: AT_WORK });
  await at.ring();
  assert.deepEqual(at.asks(), [['twin', 'look']]);
  await at.ring();
  assert.deepEqual(at.one.state().places.map(({ standing }) => standing), ['told']);
});

test('a machine that does not answer keeps the rows it told of before, and is asked again only by the person', async () => {
  const at = await desk({ says: () => ({ kind: 'here', here: AT_WORK }) });
  await at.ring();
  at.now.says = () => 'silent';
  await at.ring();
  await at.ring();
  assert.deepEqual([at.one.state().places.map(({ standing, here: there }) => [standing, there]), at.waits()], [[['silent', AT_WORK]], []]);
  at.asks();
  at.one.again(at.id());
  await settle();
  assert.deepEqual(at.asks(), [['mac', 'look']]);
});

test('a report is asked for when its row is opened, and again once the candidate stands otherwise', async () => {
  /** @param {import('../src/candidate-answers.js').Standing} now @returns {Says} */
  const standing = (now) => (_, want) => (want.do === 'report' ? { kind: 'report', report: report() } : { kind: 'here', here: here({ kept: [kept({ standing: now })] }) });
  const at = await desk({ says: standing('open') });
  await at.ring();
  at.asks();
  at.one.open(at.id(), C);
  await settle();
  assert.deepEqual(at.asks(), [['mac', 'report']]);
  await at.ring();
  assert.deepEqual(at.one.state().reports.get(at.id())?.get(C)?.report, report());
  await at.ring();
  await at.ring();
  assert.deepEqual(at.asks(), [['mac', 'look']]);
  at.now.says = standing('broken');
  await at.ring();
  await at.ring();
  assert.deepEqual(at.asks(), [['mac', 'look'], ['mac', 'report']]);
});

test('two places that keep one candidate have a report of it each', async () => {
  const studio = machine({ listener: 'studio', id: 'studio', host: 'alice-studio', keepsCandidates: true });
  const at = await desk({
    machines: [MAC, studio],
    says: (listener, want) => (want.do === 'report' ? { kind: 'report', report: report({ name: listener }) } : { kind: 'here', here: here({ kept: [kept()] }) }),
  });
  await at.ring();
  const places = at.one.state().places.map(({ id }) => id);
  for (const id of places) {
    at.one.open(id, C);
    await settle();
    await at.ring();
  }
  assert.deepEqual(at.one.state().places.map(({ id, host }) => [host, at.one.state().reports.get(id)?.get(C)?.report?.name]), [['alice-studio', 'studio'], ['bob-mac', 'mac']]);
});

test('a project that moved is said so once, and its machines are asked nothing more', async () => {
  const at = await desk({ says: () => ({ kind: 'here', here: AT_WORK }) });
  await at.ring();
  at.now.refuses = 'project_moved';
  await at.ring();
  assert.deepEqual([at.one.state().closed, at.waits()], ['This project moved to another server. Here it can only be read.', []]);
  at.now.refuses = null;
  at.asks();
  at.one.see();
  await settle();
  assert.deepEqual(at.asks(), []);
});

test('a machine whose yw is too old is named and not asked', async () => {
  const old = machine({ listener: 'old', host: 'alice-studio' });
  const at = await desk({ machines: [old, MAC] });
  assert.deepEqual([at.asks(), at.one.state().tooOld], [[['mac', 'look']], [old]]);
});
