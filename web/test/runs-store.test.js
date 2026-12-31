import assert from 'node:assert/strict';
import { test } from 'node:test';

import { createRuns } from '../src/runs-store.js';
import { settle } from './kanban-harness.js';
import { MAC, RUN, alice, bob, itemRun, machine } from './kanban-sample.js';

/** @typedef {import('../src/run-list.js').RunList} RunList */
/** @typedef {import('../src/run-list.js').ListedRun} ListedRun */
/** @typedef {import('../src/kanban-gateway.js').ReadOutcome<RunList>} ListOutcome */
/** @typedef {import('../src/kanban-gateway.js').ChangeOutcome} ChangeOutcome */

/** A run of alice's in the list. @param {Partial<ListedRun>} [over] @returns {ListedRun} */
const listed = (over = {}) => {
  const { run, holder, mine, name, standing, marks, started } = itemRun();
  return { run, holder, mine, name, standing, marks, started, changed: started, item: null, moreItems: 0, ...over };
};

/** @param {Partial<RunList>} [over] @returns {ListOutcome} */
const answer = (over = {}) => ({ kind: 'ok', value: { writable: true, runs: [listed()], more: false, unseen: 0, machine: null, ...over } });

/**
 * The list at an address, over a server whose answers the test gives, one read at a time.
 * @param {string} path
 * @param {{ change?: () => ChangeOutcome | Promise<ChangeOutcome> }} [given]
 */
function page(path, { change = () => ({ kind: 'ok', body: {} }) } = {}) {
  /** @type {{ asked: import('../src/run-list.js').Asked, answer: (answer: ListOutcome) => void }[]} */
  const reads = [];
  /** @type {import('../src/kanban-gateway.js').Change[]} */
  const sent = [];
  /** @type {{ run: () => void, ms: number }[]} */
  const timers = [];
  /** @type {string[]} */
  const pushed = [];
  const bar = { href: new URL(path, 'https://yw.example.com').href };
  const go = (/** @type {string} */ to) => {
    bar.href = new URL(to, bar.href).href;
  };
  const machines = { asked: 0 };
  let signedOut = 0;
  /** Whether each read of the list shown came, as the page was told. @type {boolean[]} */
  const told = [];
  const runs = createRuns({
    gateway: {
      runs: (asked) => new Promise((resolve) => reads.push({ asked, answer: resolve })),
      control: async () => {
        machines.asked += 1;
        return { kind: 'ok', value: { machines: [machine({ id: MAC.id, resting: [RUN] })], orders: [] } };
      },
      send: async (one) => {
        sent.push(one);
        return change();
      },
      answer: async () => ({ kind: 'ok', value: null }),
    },
    address: {
      href: () => bar.href,
      push: (to) => {
        pushed.push(to);
        go(to);
      },
      replace: go,
    },
    timer: { set: (run, ms) => timers.push({ run, ms }), clear: () => {} },
    hidden: () => false,
    onRead: (isRead) => told.push(isRead),
    onSignedOut: () => {
      signedOut += 1;
    },
    onError: (error) => {
      throw error;
    },
  });
  return {
    runs,
    reads,
    sent,
    timers,
    pushed,
    bar,
    machines,
    told,
    signedOut: () => signedOut,
    /** Answers the read made last. @param {ListOutcome} [given] */
    async answers(given = answer()) {
      reads.at(-1)?.answer(given);
      await settle();
    },
  };
}

test('over the office only the number of the new runs is read, and the machines are left alone', async () => {
  const { runs, reads, machines, answers } = page('/ui/agents');
  runs.refresh();
  assert.equal(reads[0]?.asked.limit, 1);
  await answers(answer({ unseen: 2 }));
  assert.equal(runs.state().unseen, 2);
  assert.equal(runs.state().list, null);
  assert.equal(machines.asked, 0);
});

test('turning to the runs is a step the browser can take back, and narrowing them is not', async () => {
  const { runs, pushed, bar } = page('/ui/agents');
  runs.turnTo('runs');
  assert.deepEqual(pushed, ['/ui/agents?view=runs']);
  runs.narrow({ show: 'waits' });
  assert.equal(pushed.length, 1);
  assert.match(bar.href, /view=runs&show=waits$/);
  bar.href = 'https://yw.example.com/ui/agents';
  runs.showAddress();
  assert.equal(runs.state().place.view, 'office');
});

test('runs that were asked for before the list was narrowed are not shown as those it is narrowed to', async () => {
  const { runs, reads } = page('/ui/agents?view=runs');
  runs.refresh();
  runs.narrow({ show: 'over' });
  reads[0]?.answer(answer({ unseen: 3 }));
  await settle();
  assert.equal(runs.state().current, false);
  assert.equal(runs.state().list, null);
  assert.equal(runs.state().unseen, 3, 'the number is of all runs, whatever was asked for');
  reads[1]?.answer(answer({ runs: [] }));
  await settle();
  assert.equal(runs.state().current, true);
  assert.deepEqual(runs.state().list?.runs, []);
});

test('an answer that comes after a newer one is dropped', async () => {
  const { runs, reads } = page('/ui/agents?view=runs');
  runs.refresh();
  runs.refresh();
  reads[1]?.answer(answer({ runs: [] }));
  await settle();
  reads[0]?.answer(answer());
  await settle();
  assert.deepEqual(runs.state().list?.runs, []);
});

test('the letters of a search are read together once the person pauses', () => {
  const { runs, reads, timers, bar } = page('/ui/agents?view=runs');
  runs.narrow({ q: 're' });
  runs.narrow({ q: 'refund' });
  assert.equal(reads.length, 0);
  assert.match(bar.href, /q=refund$/);
  assert.equal(timers.length, 1);
  timers[0]?.run();
  assert.deepEqual(reads.map(({ asked }) => asked.place.q), ['refund']);
});

test('more runs are asked for by the page, to the most there can be, and another list begins anew', () => {
  const { runs, reads } = page('/ui/agents?view=runs');
  for (let pages = 0; pages < 12; pages += 1) {
    runs.more();
  }
  assert.deepEqual([reads[0], reads.at(-1)].map((read) => read?.asked.limit), [100, 500]);
  runs.narrow({ sort: 'name' });
  assert.equal(reads.at(-1)?.asked.limit, 50);
});

test('a read that fails leaves the list as it was, and the page is told; one of another list shows none', async () => {
  const { runs, answers, told } = page('/ui/agents?view=runs');
  runs.refresh();
  await answers();
  runs.refresh();
  await answers({ kind: 'failed' });
  assert.deepEqual([runs.state().failed, runs.state().current], [true, true]);
  assert.deepEqual(told, [true, false]);
  runs.narrow({ whose: 'all' });
  assert.equal(runs.state().failed, false);
  await answers({ kind: 'failed' });
  assert.deepEqual([runs.state().failed, runs.state().current], [true, false]);
  assert.equal(told.length, 2);
});

test('what a member keeps of a run is sent, said, and read again', async () => {
  const { runs, reads, sent } = page('/ui/agents?view=runs');
  runs.mark(listed({ name: 'Second try' }), { pinned: true });
  runs.mark(listed({ name: 'Second try' }), { pinned: false });
  await settle();
  assert.deepEqual(sent, [{ method: 'PATCH', path: `/runs/${RUN}`, body: { pinned: true } }], 'one change of a run at a time');
  assert.equal(runs.state().said, '“Second try” stays at the top.');
  assert.equal(reads.length, 1);
});

test('a refusal is said in the words of the server, and the list is read as it stands', async () => {
  const { runs, reads } = page('/ui/agents?view=runs', { change: () => ({ kind: 'refused', code: 'run_not_over', message: 'the run goes on', details: {} }) });
  runs.mark(listed(), { archived: true });
  await settle();
  assert.equal(runs.state().said, 'the run goes on');
  assert.equal(reads.length, 1);
});

test('the form of a name stays with what was refused, and goes once the name is kept', async () => {
  /** @type {ChangeOutcome[]} */
  const answers = [{ kind: 'refused', code: 'invalid_request', message: 'a name is one line', details: { field: 'name' } }, { kind: 'ok', body: {} }];
  const { runs, sent } = page('/ui/agents?view=runs', { change: () => answers.shift() ?? { kind: 'unknown' } });
  runs.askName(listed());
  runs.rename('Second try');
  assert.equal(runs.state().naming?.sending, true);
  await settle();
  assert.deepEqual([runs.state().naming?.sending, runs.state().naming?.why], [false, 'a name is one line']);
  runs.rename('Second try');
  await settle();
  assert.equal(runs.state().naming, null);
  assert.equal(runs.state().said, 'The run is called “Second try” now.');
  assert.equal(sent.length, 2);
});

test('a name that was put away before its answer came leaves the form opened after it alone', async () => {
  for (const [answer, words] of /** @type {const} */ ([
    [{ kind: 'ok', body: {} }, 'The run is called “First” now.'],
    [{ kind: 'refused', code: 'invalid_request', message: 'a name is one line', details: { field: 'name' } }, 'a name is one line'],
  ])) {
    /** @type {(answer: ChangeOutcome) => void} */
    let answers = () => {};
    const { runs } = page('/ui/agents?view=runs', { change: () => new Promise((resolve) => { answers = resolve; }) });
    runs.askName(listed());
    runs.rename('First');
    runs.askName(null);
    runs.askName(listed());
    const opened = runs.state().naming;
    await settle();
    answers(answer);
    await settle();
    assert.equal(runs.state().naming, opened, answer.kind);
    assert.equal(runs.state().said, words);
  }
});

test('the machines are asked again while a run of the viewer is at work, and not for those of others', async () => {
  const works = { ...listed().standing, state: /** @type {const} */ ('implementing') };
  for (const [over, isAwaited] of /** @type {const} */ ([[{ holder: alice, mine: true }, true], [{ holder: bob, mine: false, marks: null }, false]])) {
    const { runs, timers, answers } = page('/ui/agents?view=runs&whose=all');
    runs.refresh();
    await answers(answer({ runs: [listed({ standing: works, ...over })] }));
    assert.equal(timers.length > 0, isAwaited);
    assert.deepEqual(runs.state().control.machines[0]?.resting, [RUN]);
  }
});

test('a session that ended is told once, whichever request finds it', async () => {
  const { runs, answers, signedOut } = page('/ui/agents?view=runs', { change: () => ({ kind: 'signed-out' }) });
  runs.refresh();
  runs.mark(listed(), { pinned: true });
  await settle();
  await answers({ kind: 'signed-out' });
  runs.end();
  assert.equal(signedOut(), 1);
  assert.equal(runs.state().isOver, true);
});
