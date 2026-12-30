import assert from 'node:assert/strict';
import { test } from 'node:test';

import { runSessions } from '../src/kanban-context.js';
import { filledWith } from '../src/kanban-filled.js';
import { NOTHING, harness, settle, showing, shown } from './kanban-harness.js';
import { RUN, alice, bob, board, card, claim, held, item, itemRun, standing, stepsOf, text, ticket } from './kanban-sample.js';

/** @template T @typedef {import('../src/kanban-gateway.js').ReadOutcome<T>} ReadOutcome */

test('an older answer that arrives late does not replace a newer board', async () => {
  const { kanban, boards } = harness();
  kanban.refresh();
  kanban.refresh();
  boards[1]?.(shown([card({ id: 2 })]));
  await settle();
  boards[0]?.(shown([card({ id: 1 })]));
  await settle();
  assert.deepEqual(kanban.state().board?.cards.map((one) => one.id), [2]);
});

test('a read that fails keeps the board last shown and says so, until one succeeds', async () => {
  const { kanban, boards } = await showing([card({ id: 1 })]);
  kanban.refresh();
  boards.shift()?.({ kind: 'failed' });
  await settle();
  assert.equal(kanban.state().failed, true);
  assert.equal(kanban.state().board?.cards.length, 1);

  kanban.refresh();
  boards.shift()?.(shown([]));
  await settle();
  assert.equal(kanban.state().failed, false);
});

test('the answer for a window closed or changed meanwhile is not shown', async () => {
  const { kanban, items } = await showing([card({ id: 1 }), card({ id: 2 })]);
  kanban.open(1);
  kanban.open(2);
  items[0]?.answer({ kind: 'missing' });
  await settle();
  assert.deepEqual(kanban.state().opened, { id: 2, part: null, status: 'reading', item: null });
});

test('opening and closing a window goes through the address and keeps the filters', async () => {
  const { kanban, bar } = await showing([card({ id: 1 })], { href: 'https://yw.example.com/ui/kanban?who=me' });
  kanban.open(1);
  assert.equal(bar.href, 'https://yw.example.com/ui/kanban/items/1?who=me');
  kanban.close();
  assert.equal(bar.href, 'https://yw.example.com/ui/kanban?who=me');
  assert.equal(kanban.state().opened, null);
  assert.equal(kanban.state().focus.card, 1, 'the focus goes back to its card');
});

/**
 * An item with the runs named, each the viewer's unless it is Bob's.
 * @param {number} id
 * @param {Readonly<Record<string, 'mine' | 'bobs'>>} runs
 * @returns {ReadOutcome<import('../src/kanban-item.js').Item>}
 */
const withRuns = (id, runs) => ({
  kind: 'ok',
  value: item({
    id,
    runs: Object.entries(runs).map(([run, whose]) => itemRun({
      run,
      holder: whose === 'mine' ? alice : bob,
      mine: whose === 'mine',
      standing: standing(),
      steps: whose === 'mine' ? 'kept' : null,
      machine: null,
    })),
  }),
});

/** The item with its runs at another state. @param {ReturnType<typeof withRuns>} read @param {import('../src/kanban-runs.js').RunState} state @returns {ReturnType<typeof withRuns>} */
const moved = (read, state) => (read.kind === 'ok'
  ? { kind: 'ok', value: { ...read.value, runs: read.value.runs.map((run) => ({ ...run, standing: standing({ state }) })) } }
  : read);

test('the steps of a run are asked for once its item says that it is the viewer’s', async () => {
  const { kanban, items, read } = harness({ href: 'https://yw.example.com/ui/kanban/items/1/runs/r-1/agents/h-1' });
  kanban.refresh();
  assert.deepEqual(read, []);
  items[0]?.answer(withRuns(1, { 'r-1': 'mine', 'r-2': 'bobs' }));
  await settle();
  assert.deepEqual(read, ['r-1 h-1']);
  assert.equal(kanban.state().feed?.status, 'reading');

  kanban.open(1, { run: 'r-2', helper: null });
  assert.equal(kanban.state().feed, null);
  assert.deepEqual(read, ['r-1 h-1'], 'another member’s are never asked for');
});

test('another session of a run is read from its start, and shows none of the steps of the one before', async () => {
  const { kanban, items, read, steps } = harness({ href: 'https://yw.example.com/ui/kanban/items/1/runs/r-1' });
  kanban.refresh();
  const list = [1, 2].map((number) => ({ number, program: 'Some Agent', began_at: '2026-03-02T09:05:00Z' }));
  const sessions = runSessions({ current: 2, list }, '$');
  items[0]?.answer({ kind: 'ok', value: item({ id: 1, runs: [itemRun({ run: 'r-1', sessions, agentSession: sessions[1] ?? null })] }) });
  await settle();
  const page = { more: false, helpers: [], ended: false, full: false, removed: false, words: null, changed: null };
  steps[0]?.({ kind: 'ok', value: { ...page, steps: stepsOf({ kind: 'said', text: text('Hi') }) } });
  await settle();
  assert.equal(kanban.state().feed?.steps.length, 1);

  kanban.open(1, { run: 'r-1', session: 2, helper: null });
  assert.deepEqual(read, ['r-1', 'r-1 session 2']);
  assert.deepEqual(kanban.state().feed?.steps, []);
});

test('word of a change to the item has the steps of the run in its window read at once', async () => {
  const { kanban, boards, items, read, steps } = harness({ href: 'https://yw.example.com/ui/kanban/items/1/runs/r-1' });
  kanban.refresh();
  items[0]?.answer(withRuns(1, { 'r-1': 'mine' }));
  await settle();
  steps[0]?.({ kind: 'ok', value: { steps: [], more: false, helpers: [], ended: false, full: false, removed: false, words: null, changed: null } });
  await settle();
  assert.deepEqual(read, ['r-1'], 'the next read is due later');

  kanban.refresh();
  items[1]?.answer(withRuns(1, { 'r-1': 'mine' }));
  await settle();
  assert.deepEqual(read, ['r-1', 'r-1']);
  assert.equal(boards.length, 2);
});

test('the machine of a run is asked for what is looked at, and once more where its work is when the run moved on', async () => {
  const { kanban, items, sent } = await showing([card({ id: 1 })], { change: { kind: 'ok', body: { ask: 1 } } });
  const asked = () => sent.map(({ path, body }) => [path, body]);
  const outputs = ['/runs/r-1/asks', { want: 'outputs' }];
  const trees = ['/runs/r-1/asks', { want: 'trees' }];
  kanban.open(1, { run: 'r-1', helper: null });
  items[0]?.answer(withRuns(1, { 'r-1': 'mine' }));
  await settle();
  kanban.looksAtFiles(true);
  assert.deepEqual(asked(), [trees], 'nobody looks at what was printed yet');

  kanban.open(1, { run: 'r-1', helper: null, shows: 'output' });
  assert.deepEqual(asked(), [trees, outputs]);

  const now = withRuns(1, { 'r-1': 'mine' });
  items[1]?.answer(now);
  await settle();
  assert.deepEqual(asked(), [trees, outputs], 'it stands as it did');
  kanban.refresh();
  items[2]?.answer(moved(now, 'waiting_for_person'));
  await settle();
  assert.deepEqual(asked(), [trees, outputs, trees]);
  kanban.looksAtFiles(false);
  kanban.refresh();
  items[3]?.answer(moved(now, 'checking'));
  await settle();
  assert.deepEqual(asked(), [trees, outputs, trees], 'nobody looks at where the work is any more');

  kanban.open(1, { run: 'r-2', helper: null });
  assert.deepEqual([kanban.state().trees.status, kanban.state().outputs.outputs], ['unasked', null], 'what one run told is not shown of another');
});

test('whoever opens files in an editor finds where they are when they come to what a run changed, or choose one there', async () => {
  let hasEditor = false;
  const { kanban, items, sent } = await showing([card({ id: 1 })], { change: { kind: 'ok', body: { ask: 1 } }, opensFiles: () => hasEditor });
  const asked = () => sent.map(({ body }) => body);
  kanban.open(1, { run: 'r-1', helper: null, shows: 'changes' });
  items[0]?.answer(withRuns(1, { 'r-1': 'mine' }));
  await settle();
  assert.deepEqual(asked(), []);
  hasEditor = true;
  kanban.editorChosen();
  kanban.open(1, { run: 'r-1', helper: null, shows: 'changes', file: 'src/round.rs' });
  assert.deepEqual(asked(), [{ want: 'trees' }]);
  kanban.open(1, { run: 'r-1', helper: null });
  kanban.open(1, { run: 'r-1', helper: null, shows: 'changes' });
  assert.deepEqual(asked(), [{ want: 'trees' }, { want: 'trees' }]);
});

/** The steps of a run that told its changes so many times. @param {number | null} changed @returns {ReadOutcome<import('../src/kanban-steps.js').StepPage>} */
const changedTo = (changed) => ({ kind: 'ok', value: { steps: [], more: false, helpers: [], ended: false, full: false, removed: false, words: null, changed } });

/** What a run changed up to a commit. @param {string} head @returns {ReadOutcome<import('../src/kanban-changes.js').Changes>} */
const changesTo = (head) => ({ kind: 'ok', value: { base: 'b45e', head, files: [], tally: { files: 0, added: 0, removed: 0 } } });

test('what a run changed is read while it is looked at, and again once its steps say that it told more', async () => {
  const { kanban, items, steps, changes, read, bar } = await showing([card({ id: 1 })]);
  kanban.open(1, { run: 'r-1', helper: null });
  items[0]?.answer(withRuns(1, { 'r-1': 'mine' }));
  await settle();
  steps[0]?.(changedTo(1));
  await settle();
  assert.equal(changes.length, 0, 'nobody looks at it yet');

  kanban.open(1, { run: 'r-1', helper: null, shows: 'changes' });
  assert.equal(bar.href, 'https://yw.example.com/ui/kanban/items/1/runs/r-1/changes');
  assert.deepEqual(changes.map(({ run }) => run), ['r-1']);
  changes[0]?.answer(changesTo('4ead'));
  await settle();
  assert.equal(kanban.state().changes.value?.head, '4ead');

  kanban.readNewSteps();
  assert.equal(read.length, 2);
  steps[1]?.(changedTo(1));
  await settle();
  assert.equal(changes.length, 1, 'what was told once is not read twice');
  kanban.readNewSteps();
  steps[2]?.(changedTo(2));
  await settle();
  assert.equal(kanban.state().changes.value?.head, '4ead', 'what was read stays until the next is there');
  assert.equal(kanban.state().changes.told, 1);
  changes[1]?.answer(changesTo('c0de'));
  await settle();
  assert.equal(kanban.state().changes.value?.head, 'c0de');
  assert.equal(kanban.state().changes.told, 2);
});

test('what reviewers said is read with the changes, and once more when it is asked for', async () => {
  const { kanban, items, steps, reviewers } = harness({ href: 'https://yw.example.com/ui/kanban/items/1/runs/r-1/changes' });
  const said = (/** @type {boolean} */ more) => ({ kind: /** @type {const} */ ('ok'), value: { status: /** @type {const} */ ('said'), pull: 'acme/widgets#9', talks: [], more } });
  kanban.refresh();
  items[0]?.answer(withRuns(1, { 'r-1': 'mine' }));
  await settle();
  steps[0]?.(changedTo(1));
  await settle();
  assert.deepEqual(reviewers.map(({ run }) => run), ['r-1']);
  reviewers[0]?.answer(said(false));
  await settle();
  kanban.readReviewers();
  reviewers[1]?.answer(said(true));
  await settle();
  assert.equal(kanban.state().reviewers.value?.more, true);
});

test('what reviewers said is read again each time the changes are looked at', async () => {
  const { kanban, items, steps, changes, reviewers } = harness({ href: 'https://yw.example.com/ui/kanban/items/1/runs/r-1/changes' });
  kanban.refresh();
  items[0]?.answer(withRuns(1, { 'r-1': 'mine' }));
  await settle();
  steps[0]?.(changedTo(1));
  await settle();
  kanban.open(1, { run: 'r-1', helper: null });
  kanban.open(1, { run: 'r-1', helper: null, shows: 'changes' });
  assert.equal(reviewers.length, 2, 'they write while the run tells nothing');
  assert.equal(changes.length, 1, 'the run changed nothing meanwhile');
  kanban.refresh();
  items[1]?.answer(withRuns(1, { 'r-1': 'mine' }));
  await settle();
  assert.equal(reviewers.length, 2, 'it is one look');
});

test('a read of the changes that failed is made again when it is asked for', async () => {
  const { kanban, items, steps, changes } = harness({ href: 'https://yw.example.com/ui/kanban/items/1/runs/r-1/changes' });
  kanban.refresh();
  items[0]?.answer(withRuns(1, { 'r-1': 'mine' }));
  await settle();
  steps[0]?.(changedTo(1));
  await settle();
  changes[0]?.answer({ kind: 'failed' });
  await settle();
  assert.equal(kanban.state().changes.status, 'failed');
  kanban.readChanges();
  changes[1]?.answer(changesTo('4ead'));
  await settle();
  assert.deepEqual(kanban.state().changes, { status: 'shown', told: 1, value: { base: 'b45e', head: '4ead', files: [], tally: { files: 0, added: 0, removed: 0 } } });
});

test('remarks go to the agent as one request, again as it was when no answer came, until the server looks at them', async () => {
  /** @param {string} code @returns {import('../src/server-door.js').ChangeOutcome} */
  const refused = (code) => ({ kind: 'refused', code, message: 'Not now.', details: {} });
  /** @type {import('../src/server-door.js').ChangeOutcome[]} */
  const left = [{ kind: 'unknown' }, refused('form_expired'), refused('store_busy'), refused('words_wait')];
  const { kanban, sent } = harness({ change: () => left.shift() ?? { kind: 'ok', body: {} } });
  kanban.remarks.write('r-1', { kind: 'line', path: 'src/fees.rs', side: 'now', line: 3, quote: 'total', text: 'Round it up.', commit: '4ead' });
  kanban.remarks.keep('r-1');
  const say = () => kanban.remarkSending.say({ id: 1, label: '#1' }, 'r-1', { text: 'Round it up.', insteadOf: '7' });
  while (left.length > 0) {
    await say();
    assert.equal(kanban.remarks.of('r-1').length, 1);
  }
  await say();
  /** @param {string} key */
  const request = (key) => ({ method: 'PUT', path: '/runs/r-1/words', body: { text: 'Round it up.', instead_of: '7', key } });
  assert.deepEqual(sent, [request('1'), request('1'), request('1'), request('1'), request('2')]);
  assert.deepEqual(kanban.remarks.of('r-1'), []);
});

const WHY = 'Cents got lost on long invoices.';

/** A run of the viewer that waits for them and told of its change. @param {string} run */
const told = (run) => itemRun({
  run,
  steps: 'kept',
  machine: null,
  story: {
    title: 'Late fees are rounded once', why: WHY, changes: [], views: [], noViews: null, checks: [], moreChecks: 0, shared: true, pull: ticket(12),
  },
});

test('a run that tells a story over the one remarked on is not read as if it were remarked on', async () => {
  const { kanban, items, read } = await showing([card({ id: 1 })]);
  kanban.open(1);
  items[0]?.answer({ kind: 'ok', value: item({ id: 1, runs: [told('r-1')] }) });
  await settle();
  kanban.remarks.write('r-1', { kind: 'point', part: 'why', nth: null, quote: WHY, text: '', commit: null });
  kanban.remarks.leave('r-1');
  assert.notEqual(kanban.state().feed, null, 'what waits for its agent stays in sight');

  kanban.refresh();
  items[1]?.answer({ kind: 'ok', value: item({ id: 1, runs: [told('r-2'), told('r-1')] }) });
  await settle();
  assert.equal(kanban.state().feed, null);
  assert.deepEqual(read, ['r-1']);
});

test('a window that turns to a run and back keeps the item it read', async () => {
  const { kanban, items, bar } = await showing([card({ id: 1 })]);
  kanban.open(1);
  items[0]?.answer(withRuns(1, { 'r-1': 'mine' }));
  await settle();
  kanban.open(1, { run: 'r-1', helper: null });
  assert.equal(kanban.state().opened?.item?.id, 1);
  assert.equal(bar.href, 'https://yw.example.com/ui/kanban/items/1/runs/r-1');

  bar.href = 'https://yw.example.com/ui/kanban/items/1';
  kanban.showAddress();
  assert.equal(kanban.state().opened?.part, null);
  assert.equal(kanban.state().opened?.item?.id, 1);
  assert.equal(kanban.state().feed, null);
});

test('going back in the browser closes the window it opened', async () => {
  const { kanban, bar } = await showing([card({ id: 1 })]);
  kanban.open(1);
  bar.href = 'https://yw.example.com/ui/kanban';
  await kanban.showAddress();
  assert.equal(kanban.state().opened, null);
});

test('turning the board into a list is a step to go back from, and other groups of it are not', async () => {
  const { kanban, bar } = await showing([card({ id: 1 })], { href: 'https://yw.example.com/ui/kanban?who=me' });
  kanban.arrange({ view: 'list' });
  assert.equal(bar.href, 'https://yw.example.com/ui/kanban?view=list&who=me');
  assert.equal(bar.steps, 1);
  kanban.arrange({ group: 'area' });
  assert.equal(bar.href, 'https://yw.example.com/ui/kanban?view=list&group=area&who=me');
  assert.equal(bar.steps, 1);
  kanban.open(1);
  kanban.close();
  assert.equal(bar.href, 'https://yw.example.com/ui/kanban?view=list&group=area&who=me', 'a window closes into the list');

  bar.href = 'https://yw.example.com/ui/kanban?who=me';
  await kanban.showAddress();
  assert.equal(kanban.state().layout.view, 'board');
  assert.equal(kanban.state().filter.who, 'me');
});

test('a subtask being written keeps its own text, apart from a new item and from the subtask of another', async () => {
  const { kanban, sent } = await showing([card({ id: 40 })], { change: { kind: 'ok', body: { item: { id: 9, title: 'Round the tax' }, parent: 40, created: true } } });
  kanban.keep('new', null, [['title', 'Export orders']]);
  kanban.keep('new', null, [['title', 'Round the tax']], 'part-of:40');
  assert.deepEqual(kanban.draft('new', null), [['title', 'Export orders']]);
  assert.deepEqual(kanban.draft('new', null, 'part-of:41'), []);

  kanban.ask('new', null, 'part-of:40');
  const subtask = filledWith([['pick', 'part-of:40'], ['parent', '40'], ['title', 'Round the tax'], ['priority', '2']]);
  const sending = kanban.send('new', null, subtask, [], 'part-of:40');
  kanban.dismiss();
  kanban.ask('new', null);
  await settle();
  assert.equal(sent.length, 1);
  assert.equal(kanban.progress('new', null).sending, false, 'the new item is not on its way');
  assert.equal(kanban.progress('new', null, 'part-of:40').sending, true);
  void sending;
});

test('the form of a new item opened while a subtask is made stays open', async () => {
  const { kanban, boards } = await showing([card({ id: 40 })], { change: { kind: 'ok', body: { item: { id: 9, title: 'Round the tax' }, parent: 40, created: true } } });
  kanban.ask('new', null, 'part-of:40');
  const sending = kanban.send('new', null, filledWith([['pick', 'part-of:40'], ['parent', '40'], ['title', 'Round the tax']]), [], 'part-of:40');
  kanban.dismiss();
  kanban.ask('new', null);
  await settle();
  boards.shift()?.(shown([card({ id: 40 }), card({ id: 9 })]));
  await sending;
  assert.equal(kanban.state().asked?.ask, 'new');
  assert.equal(kanban.state().asked?.pick, '');
});

test('going back to an item closes the form that lay over the board, which keeps what was typed', async () => {
  const { kanban, bar, items } = await showing([card({ id: 1 })]);
  kanban.ask('new', null);
  kanban.keep('new', null, [['title', 'Export orders']]);
  bar.href = 'https://yw.example.com/ui/kanban/items/1';
  kanban.showAddress();
  assert.equal(items.at(-1)?.id, 1);
  assert.equal(kanban.state().asked, null);
  assert.deepEqual(kanban.draft('new', null), [['title', 'Export orders']]);
});

test('a card put where it can go asks first; elsewhere it stays and says why', async () => {
  const { kanban, sent } = await showing([card({ id: 1 }), card({ id: 2, column: 'working', claim: claim() })]);
  kanban.move(1, 'working');
  assert.deepEqual(kanban.state().asked, { ask: 'claim', id: 1, pick: '' });

  kanban.move(2, 'history');
  assert.equal(kanban.state().asked, null);
  assert.match(kanban.state().refused?.why ?? '', /yw never merges for you/);
  assert.deepEqual(sent, [], 'a move alone sends nothing');
});

test('the place a card is dropped at means its place in the queue, and nothing to any other request', async () => {
  const { kanban } = await showing([card({ id: 1 }), card({ id: 2, column: 'waiting', reasons: [held(true)] })]);
  kanban.move(1, 'ready', 'before:5');
  assert.deepEqual(kanban.state().asked, { ask: 'reorder', id: 1, pick: 'before:5' });

  kanban.move(2, 'ready', 'end');
  assert.deepEqual(kanban.state().asked, { ask: 'lift', id: 2, pick: '3' }, 'the hold it lifts is settled when the form opens');
});

test('the similar items answered about stay when the server names another, or refuses for another reason', async () => {
  const first = { id: 4, title: 'Export orders' };
  const second = { id: 5, title: 'Export invoices' };
  const refusing = (/** @type {Record<string, unknown>} */ details) =>
    showing([], { change: { kind: 'refused', code: 'similar_items_need_answers', message: 'Say how.', details } });

  const another = await refusing({ similar: [second] });
  const asked = await another.kanban.send('new', null, filledWith([['title', 'Export'], ['answer-4', 'differs']]), [first]);
  assert.deepEqual(asked.kind === 'refused' && asked.similar, [first, second]);

  const same = await refusing({ similar: [first] });
  const again = await same.kanban.send('new', null, filledWith([['title', 'Export']]), [first]);
  assert.deepEqual(again.kind === 'refused' && again.similar, [first], 'an item is asked about once');

  const other = await refusing({});
  const kept = await other.kanban.send('new', null, filledWith([['title', '']]), [first]);
  assert.deepEqual(kept.kind === 'refused' && kept.similar, [first]);
});

test('the items to answer about go with the text they are about when it is cancelled, before the answer or after it', async () => {
  const similar = { similar: [{ id: 4, title: 'Export orders' }] };
  const { kanban } = await showing([], { change: { kind: 'refused', code: 'similar_items_need_answers', message: 'Say how.', details: similar } });
  const sending = () => {
    kanban.keep('new', null, [['title', 'Export']]);
    return kanban.send('new', null, filledWith([['title', 'Export']]), []);
  };
  await sending();
  assert.deepEqual(kanban.progress('new', null).refusal?.similar, similar.similar, 'a form closed and opened again asks about them');
  kanban.forget('new', null);
  assert.deepEqual(kanban.progress('new', null).refusal?.similar ?? [], []);

  const again = sending();
  kanban.forget('new', null);
  await again;
  assert.deepEqual(kanban.progress('new', null).refusal?.similar, []);
});

test('a change shows once the server made it and the board was read again', async () => {
  const { kanban, boards } = await showing([card({ id: 1, column: 'working', claim: claim() })]);
  kanban.move(1, 'ready');
  const sending = kanban.send('release', { id: 1, label: '#1' }, NOTHING, []);
  await settle();
  assert.equal(kanban.state().board?.cards[0]?.column, 'working', 'nothing is shown as done before');

  boards.shift()?.(shown([card({ id: 1 })]));
  assert.equal((await sending).kind, 'done');
  assert.equal(kanban.state().board?.cards[0]?.column, 'ready');
  assert.equal(kanban.state().said, '#1 is free.');
  assert.equal(kanban.state().asked, null, 'its form is closed');
  assert.equal(kanban.state().focus.card, 1);
});

test('a change that says nothing leaves what the board says as it is', async () => {
  const { kanban, boards } = await showing([card({ id: 1 })]);
  kanban.say('An item has at most 20 labels.');
  const sending = kanban.send('label', { id: 1, label: '#1' }, filledWith([['label', 'bug'], ['given', '']]), [], 'bug');
  await settle();
  boards.shift()?.(shown([card({ id: 1 })]));
  assert.equal((await sending).kind, 'done');
  assert.equal(kanban.state().said, 'An item has at most 20 labels.');
});

test('a form opened while the last change was read back stays open', async () => {
  const { kanban, boards } = await showing([card({ id: 1 }), card({ id: 2 })]);
  kanban.move(1, 'working');
  const sending = kanban.send('claim', { id: 1, label: '#1' }, NOTHING, []);
  await settle();
  kanban.ask('hold', 2);
  boards.shift()?.(shown([]));
  await sending;
  assert.deepEqual(kanban.state().asked, { ask: 'hold', id: 2, pick: '' });
});

test('a form closed unsent gives the focus back to the card it was about', async () => {
  const { kanban } = await showing([card({ id: 1 })]);
  kanban.move(1, 'working');
  kanban.dismiss();
  assert.equal(kanban.state().asked, null);
  assert.equal(kanban.state().focus.card, 1);

  const { turn } = kanban.state().focus;
  kanban.ask('new', null);
  kanban.dismiss();
  assert.equal(kanban.state().focus.turn, turn, 'a form about no card leaves the focus to the page');

  for (const [pick, id] of /** @type {const} */ ([['part-of:40', 40], ['copy:42', 42]])) {
    kanban.ask('new', null, pick);
    kanban.dismiss();
    assert.equal(kanban.state().focus.card, id, pick);
  }
});

test('a change made without a dialog, or after its dialog was closed, moves no focus', async () => {
  const { kanban, boards } = await showing([card({ id: 1 })]);
  const { turn } = kanban.state().focus;
  const noting = kanban.send('note', { id: 1, label: '#1' }, filledWith([['text', 'See the log']]), []);
  await settle();
  boards.shift()?.(shown([card({ id: 1 })]));
  await noting;
  assert.equal(kanban.state().focus.turn, turn);
});

test('a change without an answer is not called done, and the board is read to see', async () => {
  const { kanban, boards, sent } = await showing([card({ id: 1 })], { change: { kind: 'unknown' } });
  const answer = await kanban.send('release', { id: 1, label: '#1' }, NOTHING, []);
  assert.equal(answer.kind, 'refused');
  assert.match(answer.kind === 'refused' ? answer.why : '', /may or may not be done/);
  assert.equal(sent.length, 1);
  assert.equal(boards.length, 1);
});

test('a message without an answer stays typed for its reader, and is not sent again by itself', async () => {
  const { kanban, sent } = await showing([card({ id: 1 })], { change: { kind: 'unknown' } });
  const typed = /** @type {const} */ ([['to', 'bob'], ['subject', '#1'], ['body', 'Half up?']]);
  kanban.keep('write', 1, typed, 'bob');
  const answer = await kanban.send('write', { id: 1, label: '#1' }, filledWith(typed), [], 'bob');
  assert.match(answer.kind === 'refused' ? answer.why : '', /send it again as it is/i);
  assert.equal(sent.length, 1);
  assert.deepEqual(kanban.draft('write', 1, 'bob'), typed);
  assert.deepEqual(kanban.draft('write', 1, 'carol'), [], 'what was written to one is not offered to another');
});

test('an item that a link closed is named as the form named it, though it left the board before the answer came', async () => {
  const tracked = (/** @type {number} */ id, /** @type {string} */ label) => card({ id, ticket: { ...ticket(id), label } });
  const answers = /** @type {((answer: import('../src/kanban-gateway.js').ChangeOutcome) => void)[]} */ ([]);
  const { kanban, boards } = await showing([tracked(1, 'widgets#43'), tracked(2, 'widgets#44')], {
    change: new Promise((resolve) => answers.push(resolve)),
  });
  const sending = kanban.send('link', { id: 1, label: 'widgets#43' }, filledWith([['item', '2'], ['kind', 'same']]), []);
  const reading = kanban.refresh();
  boards.shift()?.(shown([tracked(1, 'widgets#43')]));
  await reading;
  answers.shift()?.({ kind: 'ok', body: { dropped: 2, existing: false } });
  await settle();
  assert.equal(kanban.state().said, 'widgets#44 is closed: it is the same work as widgets#43.');
  boards.shift()?.(shown([tracked(1, 'widgets#43')]));
  await sending;
});

test('the form of a copy reads the item it is filled in from, and only then', async () => {
  const { kanban, items } = await showing([card({ id: 42 })]);
  kanban.ask('new', null);
  assert.equal(items.length, 0);
  kanban.ask('new', null, 'copy:42');
  assert.deepEqual(items.map(({ id }) => id), [42]);
  assert.equal(kanban.state().brief.status, 'reading');
});

test('a form that changes nothing is not sent', async () => {
  const { kanban, sent } = await showing([card({ id: 1 })]);
  const fields = { title: 'A', summary: '', priority: 2, severity: null, module: null, environment: null, workType: null };
  const answer = await kanban.send('edit', { id: 1, label: '#1', fields }, filledWith([['title', 'A'], ['priority', '2']]), []);
  assert.equal(answer.kind, 'refused');
  assert.deepEqual(sent, []);
});

test('an item is read again at once when somebody changed its description meanwhile', async () => {
  const { kanban, items } = await showing([card({ id: 1 })], {
    change: { kind: 'refused', code: 'item_edited_meanwhile', message: 'Changed.', details: {} },
  });
  kanban.open(1);
  items[0]?.answer(withRuns(1, {}));
  await settle();
  const fields = { title: 'A', summary: '', priority: 2, severity: null, module: null, environment: null, workType: null };
  const read = items.length;
  await kanban.send('edit', { id: 1, label: '#1', fields }, filledWith([['title', 'A'], ['summary', 'Half up.'], ['priority', '2']]), []);
  assert.deepEqual(items.slice(read).map(({ id }) => id), [1]);
});

test('what was typed outlives a closed form, a refusal and an answer that never came, and goes once it is made', async () => {
  /** @type {[string, string][]} */
  const typed = [['text', 'See the log'], ['publish', 'yes']];
  for (const change of /** @type {import('../src/kanban-gateway.js').ChangeOutcome[]} */ ([
    { kind: 'refused', code: 'too_long', message: 'Too long.', details: {} },
    { kind: 'unknown' },
  ])) {
    const { kanban, boards } = await showing([card({ id: 1 })], { change });
    kanban.keep('note', 1, typed);
    const sending = kanban.send('note', { id: 1, label: '#1' }, filledWith(typed), []);
    await settle();
    boards.shift()?.(shown([]));
    await sending;
    assert.deepEqual(kanban.draft('note', 1), typed, change.kind);
    assert.deepEqual(kanban.draft('note', 2), [], 'it belongs to its item alone');
  }

  const made = await showing([card({ id: 1 })]);
  made.kanban.keep('note', 1, typed);
  const sending = made.kanban.send('note', { id: 1, label: '#1' }, filledWith(typed), []);
  await settle();
  made.boards.shift()?.(shown([]));
  await sending;
  assert.deepEqual(made.kanban.draft('note', 1), []);
});

test('a request is on its way until the board was read again, and every form of it is told how it went', async () => {
  const { kanban, boards } = await showing([card({ id: 1 })]);
  const sending = kanban.send('note', { id: 1, label: '#1' }, filledWith([['text', 'See the log']]), []);
  await settle();
  assert.deepEqual(kanban.progress('note', 1), { sending: true, refusal: null, done: 0 });
  assert.equal(kanban.progress('note', 2).sending, false, 'it is about its item alone');
  boards.shift()?.(shown([card({ id: 1 })]));
  await sending;
  assert.deepEqual(kanban.progress('note', 1), { sending: false, refusal: null, done: 1 });

  const refused = await showing([card({ id: 1 })], { change: { kind: 'refused', code: 'too_long', message: 'Too long.', details: {} } });
  await refused.kanban.send('note', { id: 1, label: '#1' }, filledWith([['text', 'See the log']]), []);
  assert.deepEqual(refused.kanban.progress('note', 1), { sending: false, refusal: { why: 'Too long.', similar: [] }, done: 0 });

  const ofField = await showing([card({ id: 1 })], { change: { kind: 'refused', code: 'invalid_request', message: 'No branch.', details: { field: 'base' } } });
  await ofField.kanban.send('claim', { id: 1, label: '#1' }, filledWith([['who', 'agents']]), []);
  assert.equal(ofField.kanban.progress('claim', 1).refusal?.field, 'base', 'the form says it beside its field');
});

test('a dialog closed and opened again is about the request on its way and closes with it, unless it lifts another hold', async () => {
  for (const { first, again, same } of [{ first: '', again: '1', same: true }, { first: '1', again: '2', same: false }]) {
    const { kanban, boards } = await showing([
      card({ id: 7, column: 'waiting', reasons: [held(true, { id: 1 }), held(true, { id: 2 })] }),
    ]);
    kanban.ask('lift', 7, first);
    const sending = kanban.send(
      'lift',
      { id: 7, label: '#7' },
      filledWith([['hold', '1'], ['reason', 'Decided']]),
      [],
      kanban.state().asked?.pick,
    );
    kanban.dismiss();
    kanban.ask('lift', 7, again);
    await settle();
    assert.equal(kanban.progress('lift', 7, again).sending, same, `hold ${again}`);
    boards.shift()?.(shown([]));
    await sending;
    assert.equal(kanban.state().asked === null, same, `hold ${again}`);
  }
});

test('a form about what was picked closes with its request when it was closed and opened again meanwhile', async () => {
  for (const { ask, pick, other, filled, body } of /** @type {const} */ ([
    { ask: 'apart', pick: '40', other: '50', filled: [['parent', '40'], ['reason', 'On its own']], body: { item: { id: 7 }, changes: [{ field: 'parent' }] } },
    { ask: 'name-run', pick: 'r-1', other: 'r-2', filled: [['run', 'r-1'], ['name', 'Second try']], body: {} },
    { ask: 'name-session', pick: 'r-1 2', other: 'r-1 3', filled: [['run', 'r-1'], ['session', '2'], ['name', 'Second try']], body: {} },
  ])) {
    const { kanban, boards } = await showing([card({ id: 7 })], { change: { kind: 'ok', body } });
    kanban.ask(ask, 7, pick);
    const sending = kanban.send(ask, { id: 7, label: '#7' }, filledWith(filled), [], pick);
    kanban.dismiss();
    kanban.ask(ask, 7, pick);
    await settle();
    assert.equal(kanban.progress(ask, 7, pick).sending, true, ask);
    assert.equal(kanban.progress(ask, 7, other).sending, false, `${ask} of another is another request`);
    boards.shift()?.(shown([card({ id: 7 })]));
    await sending;
    assert.equal(kanban.state().asked, null, ask);
  }
});

test('a card dropped again while its last move is on its way waits for it, and is asked about its place unless it was sent there', async () => {
  for (const { first, sent, again, asked } of [
    { first: '', sent: 'top', again: 'before:5', asked: true },
    { first: 'before:5', sent: 'top', again: 'before:5', asked: true },
    { first: '', sent: 'before:5', again: 'before:5', asked: false },
    { first: 'end', sent: 'after:9', again: 'end', asked: false },
    { first: '', sent: 'top', again: '', asked: false },
  ]) {
    const { kanban, boards } = await showing([card({ id: 1 })]);
    kanban.ask('reorder', 1, first);
    const sending = kanban.send('reorder', { id: 1, label: '#1' }, filledWith([['place', sent], ['reason', 'Urgent']]), [], first);
    kanban.dismiss();
    kanban.move(1, 'ready', again);
    await settle();
    assert.equal(kanban.progress('reorder', 1, again).sending, true);
    boards.shift()?.(shown([card({ id: 1 })]));
    await sending;
    assert.equal(kanban.progress('reorder', 1, again).sending, false);
    assert.equal(kanban.state().asked?.pick, asked ? again : undefined, `dropped at ${again}, sent to ${sent}`);
  }
});

test('the form of a move closes once the move is made, also when another place was chosen in it', async () => {
  const { kanban, boards } = await showing([card({ id: 1 })]);
  kanban.move(1, 'ready', 'before:5');
  const sending = kanban.send('reorder', { id: 1, label: '#1' }, filledWith([['place', 'top'], ['reason', 'Urgent']]), [], 'before:5');
  await settle();
  boards.shift()?.(shown([card({ id: 1 })]));
  await sending;
  assert.equal(kanban.state().asked, null);
});

test('a board that is shown tells whether it could be read again, and one never read says that itself', async () => {
  const { kanban, boards, told } = harness();
  for (const answer of [/** @type {const} */ ({ kind: 'failed' }), shown([card({ id: 1 })]), /** @type {const} */ ({ kind: 'failed' })]) {
    const read = kanban.refresh();
    boards.shift()?.(answer);
    await read;
  }
  assert.deepEqual(told, [true, false]);
});

test('a session that the event stream finds ended stops the board for good, as one a read finds ended', async () => {
  const { kanban, signedOut } = await showing([card({ id: 1 })]);
  kanban.end();
  kanban.end();
  assert.deepEqual([kanban.state().isOver, signedOut()], [true, 1]);
});

test('an ended session stops the board and is told once to the page', async () => {
  const { kanban, boards, controls, signedOut } = await showing([card({ id: 1 })]);
  controls.unshift({ kind: 'signed-out' });
  kanban.refresh();
  boards.shift()?.({ kind: 'signed-out' });
  await settle();
  assert.equal(kanban.state().isOver, true);
  assert.equal(signedOut(), 1);
});

test('a stop is on its way until the machines were read again, so its form never closes on what was asked before', async () => {
  const { kanban, boards, controls } = await showing([card({ id: 1 })], { change: { kind: 'ok', body: { order: { host: 'alice-mac' } } } });
  /** @type {() => void} */
  let tell = () => {};
  controls.unshift(new Promise((resolve) => {
    tell = () => resolve({ kind: 'ok', value: { machines: [], orders: [] } });
  }));
  const sending = kanban.send('stop', { id: 1, label: '#1' }, filledWith([['run', RUN]]), [], RUN);
  await settle();
  boards.shift()?.(shown([card({ id: 1 })]));
  await settle();
  assert.equal(kanban.progress('stop', 1, RUN).sending, true);
  tell();
  await sending;
  assert.equal(kanban.progress('stop', 1, RUN).sending, false);
});
