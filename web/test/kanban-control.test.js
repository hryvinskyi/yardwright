import assert from 'node:assert/strict';
import { test } from 'node:test';

import { branchesFrom, parseControl, takesCommandsOf, tending } from '../src/kanban-control.js';
import { orderLine, orderOn } from '../src/kanban-orders.js';
import { runAsk } from '../src/kanban-run-ask.js';
import { ContractError } from '../src/shape.js';
import { RUN, bob, card, claim, known, machine, order, pair, pullOf, run } from './kanban-sample.js';

/** @typedef {import('../src/kanban-control.js').Order} Order */

const OPENED = pullOf('acme/widgets#57');

const LISTENER = {
  listener: '0123456789abcdef0123456789abcdef',
  machine: '00000000000000000000000000000a11',
  host: 'alice-mac',
  repository: 'web',
  room: 2,
  resting: ['r-ba9876543210'],
  lacks: ['forge_sign_in'],
  agents: [
    { profile: null, implementer: { program: 'Some Agent', model: 'example-1' }, reviewer: { program: 'Other Agent', effort: 'high' }, unreviewed: null, why: null },
    { profile: 'quick', implementer: null, reviewer: null, unreviewed: null, why: 'None is installed.' },
    { profile: 'short', implementer: { program: 'Some Agent' }, reviewer: null, unreviewed: 'None is installed.', why: null },
  ],
  pipelines: [
    { name: 'bug', title: null, why: 'It does not fit.', answer_only: false },
    { name: 'plan', title: 'A plan first', why: null, answer_only: true },
  ],
  shows_setup: true,
  takes_commands: false,
  names_files: true,
  begins_from: true,
  ends_and_checks: true,
  keeps_candidates: true,
  version: '1.3.2',
  newer_version: '1.4.0',
};
const PLACED = {
  id: 6, kind: 'start', item: 5, run: null, listener: LISTENER.listener, host: 'alice-mac', standing: 'waiting', why: null, placed_at: '2026-03-02T09:00:00Z',
};
const ASKED = { base: 'main', profile: null, pipeline: 'plan', from: { pull: { pr: 'acme/widgets#12', way: 'go_on' } }, branch: null, opens: 'draft' };

test('branches are asked of the machine of a run only where it listens in one repository', () => {
  const its = { machine: { id: LISTENER.machine, host: 'alice-mac' } };
  const web = machine({ id: LISTENER.machine, listener: 'web', repository: 'web', beginsFrom: true });
  const api = machine({ id: LISTENER.machine, listener: 'api', repository: 'api', beginsFrom: true });
  const other = machine({ id: 'another', listener: 'other', repository: 'api', beginsFrom: true });
  assert.equal(branchesFrom(known([other, web]), its), web);
  assert.equal(branchesFrom(known([web, api]), its), null);
});

test('what the server says of the machines and of what they were asked is read, and another shape is refused where it differs', () => {
  assert.deepEqual(parseControl({ listeners: [LISTENER], orders: [PLACED, { ...PLACED, id: 5, asked: ASKED }] }), {
    machines: [{
      listener: LISTENER.listener, id: LISTENER.machine, host: 'alice-mac', repository: 'web', room: 2, resting: ['r-ba9876543210'], lacks: ['forge_sign_in'],
      agents: [
        pair(null, 'example-1'),
        { profile: 'quick', does: null, reviews: null, unreviewed: null, why: 'None is installed.' },
        { ...pair('short'), reviews: null, unreviewed: 'None is installed.' },
      ],
      pipelines: [
        { name: 'bug', title: null, why: 'It does not fit.', answerOnly: false },
        { name: 'plan', title: 'A plan first', why: null, answerOnly: true },
      ],
      showsSetup: true,
      takesCommands: false,
      namesFiles: true,
      beginsFrom: true,
      endsAndChecks: true,
      keepsCandidates: true,
      version: '1.3.2',
      newerVersion: '1.4.0',
    }],
    orders: [{
      id: 6, kind: 'start', item: 5, run: null, listener: LISTENER.listener, host: 'alice-mac', standing: 'waiting', why: null, asked: null,
    }, {
      id: 5, kind: 'start', item: 5, run: null, listener: LISTENER.listener, host: 'alice-mac', standing: 'waiting', why: null,
      asked: { base: 'main', profile: null, pipeline: 'plan', from: { kind: 'pull', pr: 'acme/widgets#12', way: 'go_on' }, branch: null, opens: 'draft' },
    }],
  });
  /** @type {[unknown, string][]} */
  const broken = [
    [{ listeners: [{ ...LISTENER, room: -1 }], orders: [] }, '$.listeners[0].room'],
    [{ listeners: [{ ...LISTENER, lacks: ['patience'] }], orders: [] }, '$.listeners[0].lacks[0]'],
    [{ listeners: [{ ...LISTENER, agents: [{ profile: 'quick', implementer: null, reviewer: null, unreviewed: null, why: null }] }], orders: [] }, '$.listeners[0].agents[0].implementer'],
    [{ listeners: [{ ...LISTENER, pipelines: [{ name: 'plan', title: null, why: null, answer_only: false }] }], orders: [] }, '$.listeners[0].pipelines[0].title'],
    [{ listeners: [], orders: [{ ...PLACED, kind: 'erase' }] }, '$.orders[0].kind'],
    [{ listeners: [], orders: [{ ...PLACED, standing: 'lost' }] }, '$.orders[0].standing'],
    [{ listeners: [], orders: [{ ...PLACED, asked: { ...ASKED, opens: 'later' } }] }, '$.orders[0].asked.opens'],
  ];
  for (const [body, path] of broken) {
    assert.throws(() => parseControl(body), (error) => error instanceof ContractError && error.message.includes(path), path);
  }
});

test('the commands of a run are changed from here only where its own machine takes that', () => {
  const works = run();
  const another = { id: '00000000000000000000000000000b0b', listener: 'b0b00000b0b00000b0b00000b0b00000' };
  assert.equal(takesCommandsOf(known([machine({ ...another, takesCommands: false }), machine()]), works), true);
  assert.equal(takesCommandsOf(known([machine(another), machine({ takesCommands: false })]), works), false);
});

const HEARD = known([machine()]);
const FULL = known([machine({ room: 0 })]);
const DEAF = known([machine({ listener: 'b0b00000b0b00000b0b00000b0b00000' })]);

/** @type {[string, import('../src/kanban-control.js').Known, Partial<Order>, string][]} */
const WORDS = [
  ['a start the machine can take', HEARD, { kind: 'start' }, 'Starts on alice-mac'],
  ['a stop', HEARD, { kind: 'stop' }, 'Stops…'],
  ['going on', HEARD, { kind: 'resume' }, 'Goes on…'],
  ['a start a machine without room keeps waiting', FULL, { kind: 'start' }, 'Waits: alice-mac has no room'],
  ['a stop, which takes no room', FULL, { kind: 'stop' }, 'Stops…'],
  ['going on, which takes room', FULL, { kind: 'resume' }, 'Waits: alice-mac has no room'],
  ['bringing the base in', HEARD, { kind: 'bring_in_base' }, 'Brings the base in…'],
  ['bringing the base in, which the machine refused', HEARD, { kind: 'bring_in_base', standing: 'refused' }, 'Did not bring the base in'],
  ['a request to a checkout that does not listen, though another on its machine does', DEAF, { kind: 'stop' }, 'Waits: alice-mac does not listen'],
  ['a request the machine took, which no longer waits for it to listen', DEAF, { kind: 'start', standing: 'taken' }, 'Starts on alice-mac'],
  ['a start the machine refused', HEARD, { kind: 'start', standing: 'refused' }, 'Did not start'],
  ['a stop the machine refused', HEARD, { kind: 'stop', standing: 'refused' }, 'Did not stop'],
  ['going on, which the machine refused', HEARD, { kind: 'resume', standing: 'refused' }, 'Did not go on'],
  ['a publication', HEARD, { kind: 'publish' }, 'Publishes what the run left…'],
  ['another target', HEARD, { kind: 'retarget' }, 'Changes the target…'],
  ['going on from the commits of others', HEARD, { kind: 'go_on_from' }, 'Goes on from the new commits…'],
  ['a publication the machine refused', HEARD, { kind: 'publish', standing: 'refused' }, 'Did not publish it'],
  ['another target, which the machine refused', HEARD, { kind: 'retarget', standing: 'refused' }, 'Did not change the target'],
  ['going on from the commits of others, which the machine refused', HEARD, { kind: 'go_on_from', standing: 'refused' }, 'Did not go on from the new commits'],
  ['a request a machine that listens cannot carry out yet', FULL, { kind: 'publish', why: 'It is too old.' }, 'Waits: alice-mac cannot do it yet'],
  ['a request no machine took in time', HEARD, { standing: 'lapsed' }, 'alice-mac did not take it'],
  ['a request that was taken and never answered', HEARD, { standing: 'unheard' }, 'alice-mac said nothing'],
];

for (const [what, now, over, words] of WORDS) {
  test(`${what} reads “${words}”`, () => {
    assert.equal(orderLine(order(over), now).label.words, words);
  });
}

test('beside a request stands what the person needs to know: the command, the machine’s own words, or where to look first', () => {
  const beside = (/** @type {Partial<Order>} */ over, now = HEARD) => {
    const { note, command } = orderLine(order(over), now);
    return { note, command };
  };
  assert.deepEqual(beside({}), { note: null, command: null });
  assert.equal(beside({}, DEAF).command, 'yw run listen');
  assert.deepEqual(beside({ standing: 'refused', why: 'The pool is full.' }), { note: 'The pool is full.', command: null });
  assert.deepEqual(beside({ why: 'It is too old.' }), { note: 'It is too old.', command: null }, 'one that waits says what holds it up');
  assert.match(beside({ kind: 'retarget', standing: 'taken' }).note ?? '', /tied to its target run with the next commit/);
  assert.deepEqual(beside({ standing: 'unheard' }), { note: 'It may have begun. Look at alice-mac first.', command: null });
});

test('a request that waits can be taken back, one that was taken cannot, and one that came to nothing is put away', () => {
  const undone = (/** @type {Order['standing']} */ standing) => orderLine(order({ standing }), HEARD).undo;
  assert.equal(undone('waiting'), 'Take it back');
  assert.equal(undone('taken'), null);
  assert.equal(undone('refused'), 'Put away');
  assert.equal(undone('lapsed'), 'Put away');
  assert.equal(undone('unheard'), 'Put away');
});

const free = card();
const taken = card({ column: 'working', claim: claim({ holder: bob, mine: false }) });
const byHand = card({ column: 'review', claim: claim(), pulls: [pullOf('acme/widgets#12')] });

/** A start that was refused. @param {import('../src/kanban-began.js').Began['from']} from where it was to begin @returns {Partial<Order>} */
const refusedAt = (from) => ({ standing: 'refused', asked: { base: null, profile: null, from, pipeline: null, branch: null, opens: null } });
const inTwelve = refusedAt({ kind: 'pull', pr: 'acme/widgets#12', way: 'go_on' });
const atWork = card({ column: 'working', claim: claim({ byRun: true }), run: run() });
const carried = card({ ...atWork, run: run({}, { tended: 'carried' }) });
const resting = card({ ...atWork, run: run({}, { tended: 'resting' }) });
const heldUp = card({ ...atWork, run: run({ heldUp: true }, { tended: 'carried' }) });
const over = card({ ...atWork, run: run({ state: 'stopped' }) });

/** @type {[string, import('../src/kanban-cards.js').Card, Partial<Order>, boolean][]} */
const SHOWN = [
  ['a start of this item', free, {}, true],
  ['a start of another item', free, { item: 8 }, false],
  ['a start whose run is on the card, which speaks for itself', atWork, { standing: 'taken', run: RUN }, false],
  ['a start that waits while the item is claimed, so that it can be taken back', taken, {}, true],
  ['a start that was refused, once somebody claimed the item', taken, { standing: 'refused' }, false],
  ['a start in the pull request the viewer has in review, which was refused', byHand, inTwelve, true],
  ['a start in a pull request of another repository, which was refused, though the viewer has one of that number in review', byHand, refusedAt({ kind: 'pull', pr: 'acme/api#12', way: 'go_on' }), false],
  ['a start beside the pull request the viewer has in review, which was refused', byHand, refusedAt({ kind: 'pull', pr: 'acme/widgets#12', way: 'beside' }), false],
  ['a start from the base that was refused, once the viewer claimed the item by hand', byHand, refusedAt(null), false],
  ['a start that was refused, under a claim that a run of theirs made', card({ ...byHand, claim: claim({ byRun: true }) }), inTwelve, false],
  ['a start that was refused, once an earlier run on the claim they made is over', card({ ...byHand, run: run({ state: 'stopped' }) }), inTwelve, true],
  ['a start that was refused, while a run is at work on the claim they made', card({ ...byHand, run: run() }), inTwelve, false],
  ['a start nobody took, once somebody claimed the item', taken, { standing: 'lapsed' }, false],
  ['a start that may have begun, though somebody claimed the item', taken, { standing: 'unheard' }, true],
  ['a start of an item that is done', card({ column: 'history', done: { by: bob, at: new Date('2026-03-01T10:00:00Z') } }), {}, false],
  ['a stop of the run on the card', atWork, { kind: 'stop', run: RUN }, true],
  ['a stop of an earlier run', atWork, { kind: 'stop', run: 'r-ba9876543210' }, false],
  ['a stop of a run that is over', over, { kind: 'stop', run: RUN, standing: 'refused' }, false],
  ['going on with a held-up run, which was refused', heldUp, { kind: 'resume', run: RUN, standing: 'refused' }, true],
  ['going on, which was refused, with a run nothing works on', resting, { kind: 'resume', run: RUN, standing: 'refused' }, true],
  ['going on, which was refused, with a run that goes on all the same', carried, { kind: 'resume', run: RUN, standing: 'refused' }, false],
];

for (const [what, on, about, shown] of SHOWN) {
  test(`a card ${shown ? 'tells of' : 'does not tell of'} ${what}`, () => {
    assert.equal(orderOn(on, known([], [order(about)])) !== null, shown);
  });
}

test('of two requests about one run the later is told', () => {
  const both = known([], [order({ id: 9, kind: 'resume', run: RUN }), order({ id: 8, kind: 'stop', run: RUN, standing: 'refused' })]);
  assert.equal(orderOn(heldUp, both)?.id, 9);
});

test('nothing works on a run its machine names so; it is worked on when the machine listens and does not, and unknown when it does not listen', () => {
  const on = (/** @type {readonly import('../src/kanban-control.js').Machine[]} */ machines) => tending(known(machines), run());
  assert.equal(on([machine(), machine({ resting: [RUN] })]), 'resting');
  assert.equal(on([machine()]), 'carried');
  assert.equal(on([machine({ id: '00000000000000000000000000000b0b' })]), 'unknown');
  assert.equal(tending(known([machine({ resting: [RUN] })]), run({}, { machine: null })), 'unknown');
});

/** @param {ReturnType<typeof runAsk>} ask */
const commands = ({ ways }) => ways.map(({ command }) => command);

test('a run is stopped or goes on from here once its machine listens; until then the form names the machine and the commands to run there', () => {
  const stop = runAsk('stop', atWork, RUN, known([]));
  assert.equal(stop.stops, 'alice-mac does not listen now.');
  assert.deepEqual(commands(stop), ['yw run listen', `yw run stop ${RUN}`]);
  assert.equal(stop.ways.at(-1)?.words, 'Or do it there yourself:');
  assert.deepEqual(commands(runAsk('resume', heldUp, RUN, known([]))), ['yw run listen', `yw run resume ${RUN}`]);

  const heard = runAsk('stop', atWork, RUN, HEARD);
  assert.equal(heard.stops, null);
  assert.deepEqual(commands(heard), []);
});

test('a run whose machine did not say which one it is gets the command in place of the action', () => {
  const ask = runAsk('stop', card({ ...atWork, run: run({}, { machine: null }) }), RUN, HEARD);
  assert.notEqual(ask.stops, null);
  assert.deepEqual(commands(ask), [`yw run stop ${RUN}`]);
});

test('while it is not known which machines listen, nothing is asked of one', () => {
  assert.equal(runAsk('stop', atWork, RUN, known([], [], 'failed')).stops, 'Whether alice-mac listens is not known now.');
  assert.notEqual(runAsk('stop', atWork, RUN, known([], [], 'reading')).stops, null);
});

const completed = card({
  column: 'history',
  done: { by: bob, at: new Date('2026-03-01T10:00:00Z') },
  run: run({ state: 'waiting_for_person' }, { runner: { holder: bob, mine: true } }),
});

const released = card({
  column: 'waiting',
  run: run({ state: 'waiting_for_person' }, { runner: { holder: bob, mine: true } }),
});

/** @type {[string, 'stop' | 'resume' | 'bring_in_base', import('../src/kanban-cards.js').Card | null, readonly Order[], RegExp][]} */
const IDLE = [
  ['a run that is over is not stopped', 'stop', over, [], /over already/],
  ['a form about a run that left the card stays about that run', 'stop', card({ ...atWork, run: run({}, { run: 'r-ba9876543210' }) }), [], /no claim on the item any more/],
  ['a run whose claim was released is asked nothing, though its item still names it', 'bring_in_base', released, [], /no claim on the item any more/],
  ['a run whose item is on the board no more is asked nothing', 'resume', null, [], /no claim on the item any more/],
  ['a run whose item is completed while the form is open is asked nothing', 'bring_in_base', completed, [], /The item is completed/],
  ['a run that opens its pull request is not stopped', 'stop', card({ ...atWork, run: run({ state: 'publishing' }) }), [], /cannot be stopped/],
  ['a run that left its pull request to people has nothing to stop', 'stop', card({ ...atWork, run: run({ state: 'waiting_for_person' }) }), [], /waits for you/],
  ['a run at work goes on without being told', 'resume', carried, [], /at work already/],
  ['a run at work gets its base without being asked to', 'bring_in_base', carried, [], /only while its pull request waits for you/],
  ['a stop is asked for once', 'stop', atWork, [order({ kind: 'stop', run: RUN })], /asked already/],
  ['a run that was asked to stop does not go on before that is taken back', 'resume', heldUp, [order({ kind: 'stop', run: RUN })], /asked alice-mac to stop it/],
];

for (const [what, kind, on, orders, why] of IDLE) {
  test(what, () => {
    assert.match(runAsk(kind, on, RUN, known([machine()], orders)).stops ?? '', why);
  });
}

test('a run that left its pull request to people goes on with what it was told or asked for since', () => {
  const ask = runAsk('resume', card({ ...atWork, run: run({ state: 'waiting_for_person' }) }), RUN, HEARD);
  assert.equal(ask.stops, null);
  assert.match(ask.says, /what you told it, or with the review or the return you asked for, in the same pull request/);
});

test('the base is brought into a run whose pull request waits, by its machine or by the command there', () => {
  const published = card({ ...atWork, run: run({ state: 'waiting_for_person' }) });
  assert.equal(runAsk('bring_in_base', published, RUN, HEARD).stops, null);
  assert.deepEqual(commands(runAsk('bring_in_base', published, RUN, known([]))), ['yw run listen', `yw run bring-in-base ${RUN}`]);
});

const ABLE = known([machine({ beginsFrom: true })]);

/** What is asked of a run at its pull request, the command for it, and the one once the form has the names. @type {['publish' | 'retarget' | 'go_on_from', string, string][]} */
const AT_ITS_PULL = [
  ['publish', `yw run publish ${RUN}`, `yw run publish ${RUN}`],
  ['retarget', `yw run retarget ${RUN} --base <branch>`, `yw run retarget ${RUN} --base 'release/2'`],
  ['go_on_from', `yw run go-on-from ${RUN} <commit>`, `yw run go-on-from ${RUN} '${'b'.repeat(40)}'`],
];

for (const [kind, command, whole] of AT_ITS_PULL) {
  test(`“${kind}” is asked of a run that waits for its person alone, by a machine that can do it or by the command there`, () => {
    const waits = card({ ...atWork, run: run({ state: 'waiting_for_person' }) });
    assert.equal(runAsk(kind, waits, RUN, ABLE).stops, null);
    assert.match(runAsk(kind, waits, RUN, HEARD).stops ?? '', /^The yw on alice-mac is too old/);
    assert.deepEqual(commands(runAsk(kind, waits, RUN, known([]))), ['yw run listen', command]);
    assert.deepEqual(commands(runAsk(kind, waits, RUN, known([]), { base: 'release/2', head: 'b'.repeat(40) })), ['yw run listen', whole]);
    assert.equal(runAsk(kind, waits, RUN, known([])).ways.at(-1)?.words, 'Or do it there yourself. An older yw has to be updated first:');
    const nowhere = card({ ...waits, run: run({ state: 'waiting_for_person' }, { machine: null }) });
    assert.equal(runAsk(kind, nowhere, RUN, ABLE).ways.at(-1)?.words, 'Run this on the machine it works on. An older yw has to be updated first:');
    assert.match(runAsk(kind, carried, RUN, ABLE).stops ?? '', /waits for you/);
    assert.notEqual(orderOn(waits, known([], [order({ kind, run: RUN })])), null);
  });
}

test('a request that ended keeps nobody from asking again, and a stop may take the place of going on', () => {
  assert.equal(runAsk('stop', atWork, RUN, known([machine()], [order({ kind: 'stop', run: RUN, standing: 'refused' })])).stops, null);
  assert.equal(runAsk('stop', heldUp, RUN, known([machine()], [order({ kind: 'resume', run: RUN })])).stops, null);
});

test('the form of a stop says what becomes of the work: a pull request stays, and a claim the run made is released', () => {
  const said = (/** @type {Partial<import('../src/kanban-cards.js').Card>} */ on) => runAsk('stop', card({ ...atWork, ...on }), RUN, HEARD).says;
  assert.match(said({}), /stays on its branch.* claim is released/);
  assert.match(said({ run: run({ state: 'waiting_for_ci' }) }), /pull request stays.* waits for you/);
  assert.doesNotMatch(said({ claim: claim() }), /released/, 'a claim the person made stays theirs');
  const opened = { pulls: [OPENED] };
  assert.match(said(opened), /pull request of the run waits for you again.* opened none releases its claim/);
  assert.doesNotMatch(said({ ...opened, claim: claim() }), /releases/);
  assert.doesNotMatch(said({ pulls: [{ ...OPENED, state: 'merged' }] }), /waits for you/);
  assert.match(said({ column: 'ready', claim: null, run: run({ state: 'preparing' }, { runner: { holder: bob, mine: true } }) }), /not claimed the item yet/);
});
