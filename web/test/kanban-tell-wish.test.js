import assert from 'node:assert/strict';
import { test } from 'node:test';

import { currentSession } from '../src/kanban-context.js';
import { filledWith } from '../src/kanban-filled.js';
import { choiceOf, isNewSessionAdvised, oldYwWords, putOffWords, startWish, wishEntries, wishIn } from '../src/kanban-tell-wish.js';
import { NO_WISH, runWishes, wishWords } from '../src/kanban-wishes.js';
import { MAC, known, machine, pair } from './kanban-sample.js';

/** @typedef {import('../src/kanban-wishes.js').Wish} Wish */
/** @typedef {import('../src/kanban-control.js').Pair} Pair */

/** @param {string | null} profile @returns {Wish} */
const asks = (profile, newSession = false) => ({ newSession, agents: { profile } });

/** @type {Wish} */
const ANEW = { newSession: true, agents: null };

/** What a machine tells of a run in the last of `count` sessions. @param {object} [over] @param {{ count?: number, session?: object }} [of] */
const told = (over = {}, { count = 1, session = {} } = {}) => ({
  current: count,
  list: Array.from({ length: count }, (_, at) => ({ number: at + 1, program: 'Some Agent', model: 'large', began_at: '2026-03-02T09:05:00Z', ...session })),
  takes: ['new_session', 'agents'],
  ...over,
});

/** Agents of another program than the one at work. @param {string} profile @returns {Pair} */
const other = (profile) => ({ profile, does: { program: 'Other Agent', model: null, effort: 'high' }, reviews: null, unreviewed: null, why: null });

/** @type {Pair} */
const ODD = { profile: 'odd', does: null, reviews: null, unreviewed: null, why: 'None is installed.' };

const AGENTS = [pair(null, 'large'), pair('fast', 'small'), other('careful'), ODD];

/**
 * @param {ReturnType<typeof told>} [sessions]
 * @param {import('../src/kanban-control.js').Known} [control]
 * @returns {import('../src/kanban-tell-wish.js').Ground}
 */
const ground = (sessions = told(), control = known([machine({ agents: AGENTS })])) => ({
  run: { agentSession: currentSession(sessions, '$'), wishes: runWishes(sessions, '$'), machine: MAC },
  control,
  areas: ['api:billing'],
});

const FULL = told({}, { count: 100 });

test('agents of another program always begin a new session, and others only when that is asked for', () => {
  /** @param {Wish} chosen */
  const session = (chosen) => {
    const { wish, session: drawn } = choiceOf(chosen, ground());
    return [wish.newSession, drawn?.checked, drawn?.fixed];
  };
  assert.deepEqual(session(asks('fast')), [false, false, false], 'another model of the same program goes on with the talk');
  assert.deepEqual(session(asks('fast', true)), [true, true, false]);
  assert.deepEqual(session(asks('careful')), [true, true, true]);
  assert.match(choiceOf(asks('careful'), ground()).session?.words ?? '', /Another program cannot go on with this session/);
});

test('the agents to choose are those of the run’s machine beside the one at work, and one that cannot work says why', () => {
  /** @param {Wish} chosen @param {import('../src/kanban-tell-wish.js').Ground} on */
  const rows = (chosen, on) => choiceOf(chosen, on).agents?.rows.map(({ title, says, out, on: isOn }) => [title, says.join(), out, isOn]);
  assert.deepEqual(rows(NO_WISH, ground()), [
    ['The same agent', 'Some Agent · large', false, true],
    ['fast', 'Some Agent · small', false, false],
    ['careful', 'Other Agent · high', false, false],
    ['odd', 'None is installed.', true, false],
  ]);
  const changed = ground(told({}, { session: { model: 'older' } }));
  assert.deepEqual(rows(asks(null), changed)?.slice(0, 2), [
    ['The same agent', 'Some Agent · older', false, false],
    ['As the machine is set', 'Some Agent · large', false, true],
  ], 'the machine was set to another one since');
  assert.deepEqual(rows(asks('gone'), ground())?.at(-1), ['gone', 'alice-mac names no such agents any more.', false, true]);
});

test('of several checkouts of the machine the one with the areas of the item names the agents', () => {
  const control = known([machine({ repository: 'web', agents: [pair(null), pair('drawing')] }), machine({ agents: AGENTS })]);
  assert.deepEqual(choiceOf(NO_WISH, ground(told(), control)).agents?.rows.map(({ title }) => title), ['The same agent', 'fast', 'careful', 'odd']);
});

/** @type {[string, import('../src/kanban-control.js').Known, RegExp][]} */
const OBSTACLES = [
  ['the machines are not read yet', known([], [], 'reading'), /^Looking/],
  ['the machines could not be read', known([], [], 'failed'), /is not known now/],
  ['the machine does not listen', known([machine({ id: 'b0b', agents: AGENTS })]), /^alice-mac does not listen/],
  ['the machine does not tell its agents', known([machine()]), /^alice-mac does not tell its agents/],
  ['the machine names the one at work alone', known([machine({ agents: [pair(null, 'large')] })]), /^alice-mac names no other agents/],
];

for (const [what, control, why] of OBSTACLES) {
  test(`no other agent can be chosen while ${what}, and a new session can`, () => {
    const { agents, session } = choiceOf(NO_WISH, ground(told(), control));
    assert.deepEqual([agents?.rows, session?.fixed], [[], false]);
    assert.match(agents?.obstacle?.words ?? '', why);
  });
}

test('agents that were asked for before their machine went silent can be given up', () => {
  const { agents, wish } = choiceOf(asks('fast'), ground(told(), known([])));
  assert.deepEqual(agents?.rows.map(({ title, on }) => [title, on]), [['The same agent', false], ['fast', true]]);
  assert.equal(agents?.obstacle?.remedy?.command, 'yw run listen');
  assert.deepEqual(wish, asks('fast'));
  const givenUp = choiceOf(NO_WISH, ground(told(), known([])), { profile: 'fast' });
  assert.deepEqual(givenUp.agents?.rows.map(({ title, on }) => [title, on]), [['The same agent', true], ['fast', false]], 'they stay under the keyboard');
});

test('a run with as many sessions as it can have is asked for no new one, nor for agents that need one', () => {
  const { wish, session, agents, leftOut } = choiceOf(ANEW, ground(FULL));
  assert.deepEqual([wish, session?.checked, session?.fixed], [NO_WISH, false, true]);
  assert.match(session?.words ?? '', /^This run has had 100 sessions, the most it can have/);
  assert.match(leftOut, /100 sessions/);
  assert.deepEqual(agents?.rows.map(({ title, out }) => [title, out]), [['The same agent', false], ['fast', false], ['careful', true], ['odd', true]]);
  assert.match(agents?.rows[2]?.says.join(' ') ?? '', /needs a new session/);
  assert.deepEqual(choiceOf(asks('careful', true), ground(FULL)).wish, NO_WISH);
  assert.equal(choiceOf(NO_WISH, ground(told({}, { count: 99 }))).session?.fixed, false);
});

test('only what the yw of the run says it can do is offered, and what waits for another is left out of the form and told so', () => {
  /** @param {object} over @param {Wish} [chosen] */
  const offered = (over, chosen = NO_WISH) => {
    const { agents, session, wish, leftOut } = choiceOf(chosen, ground(told(over)));
    return [agents !== null, session !== null, wish, leftOut === ''];
  };
  assert.deepEqual(offered({ takes: undefined }), [false, false, NO_WISH, true]);
  assert.deepEqual(offered({ takes: ['new_session', 'time_travel'] }), [false, true, NO_WISH, true]);
  assert.deepEqual(offered({ takes: ['agents'] }), [true, false, NO_WISH, true]);
  assert.deepEqual(offered({ takes: undefined }, asks('fast', true)), [false, false, NO_WISH, false]);
  const untold = choiceOf(NO_WISH, { ...ground(), run: { agentSession: null, wishes: null, machine: MAC } });
  assert.deepEqual([untold.agents, untold.session], [null, null], 'the machine told of no session');
});

/** @type {[Wish, string, string][]} */
const NAMED = [
  [NO_WISH, 'Same agent, same session', ''],
  [ANEW, 'Same agent, new session', 'In a new session.'],
  [asks('fast'), 'Agents called fast, same session', 'With the agents called fast.'],
  [asks('fast', true), 'Agents called fast, new session', 'In a new session, with the agents called fast.'],
  [asks(null), 'Usual agents, same session', 'With the usual agents of its machine.'],
];

for (const [wish, label, words] of NAMED) {
  test(`what is asked for is named while its choice is folded and once it waits: ${label}`, () => {
    const changed = ground(told({}, { session: { model: 'older' } }));
    assert.deepEqual([choiceOf(wish, changed).label, wishWords(wish)], [label, words]);
  });

  test(`a form keeps what is chosen in it: ${label}`, () => {
    assert.deepEqual(wishIn(filledWith(wishEntries(wish))), wish);
  });
}

test('a change begins with what the words ask for, and with what was chosen beside them', () => {
  const words = { key: 'w-1', wish: asks('fast') };
  /** @param {string} insteadOf @param {Wish} wish */
  const typed = (insteadOf, wish) => filledWith([['instead_of', insteadOf], ...wishEntries(wish)]);
  assert.deepEqual(startWish(filledWith([]), words), asks('fast'));
  assert.deepEqual(startWish(typed('w-1', NO_WISH), words), NO_WISH, 'it was taken out of the change before');
  assert.deepEqual(startWish(typed('', ANEW), words), asks('fast', true));
  assert.deepEqual(startWish(typed('w-0', asks('careful')), words), asks('careful'));
  assert.deepEqual(startWish(typed('', ANEW), null), ANEW);
});

/** What the machine says of words sent under `w-1`. @param {string} why */
const putOff = (why) => runWishes(told({ put_off: { key: 'w-1', why } }), '$').putOff;

/** @type {[string, Wish, RegExp][]} */
const PUT_OFF = [
  ['no_agents', asks('fast'), /^This machine has no agents called “fast” any more\. Choose others, or take it back\.$/],
  ['not_ready', asks('fast'), /agents called “fast” cannot work on this machine now/],
  ['not_ready', asks(null), /usual agents of this machine cannot work now/],
  ['too_many_sessions', ANEW, /100 sessions/],
  ['the_moon_is_full', ANEW, /did not say why in words this page knows/],
];

for (const [why, wish, says] of PUT_OFF) {
  test(`words that the machine put off say why and what to do: ${why}, ${wishWords(wish)}`, () => {
    assert.match(putOffWords(putOff(why), { key: 'w-1', wish }, 'waits') ?? '', says);
  });
}

test('words are said to be put off only when they are the ones the machine saw, and can still be changed', () => {
  const words = { key: 'w-1', wish: asks('fast') };
  /** @type {readonly import('../src/kanban-words.js').RoomOfWords[]} */
  const rooms = ['waits', 'rests', 'held', 'taken', 'unheard', 'gone'];
  assert.deepEqual(rooms.filter((room) => putOffWords(putOff('no_agents'), words, room) !== null), ['waits', 'rests']);
  assert.equal(putOffWords(putOff('no_agents'), { ...words, key: 'w-2' }, 'waits'), null);
  assert.equal(putOffWords(null, words, 'waits'), null);
});

test('words that wait for a newer yw say which of what goes with them the old one does not take', () => {
  const pictures = [{ key: 'p-1', name: 'cart.png', size: 9 }];
  /** @param {Wish} wish @param {readonly import('../src/kanban-steps.js').WordPicture[]} shown */
  const says = (wish, shown) => /too old to (.*?), so/.exec(oldYwWords({ wish, pictures: shown }))?.[1];
  assert.equal(says(NO_WISH, pictures), 'take pictures');
  assert.equal(says(ANEW, []), 'start a new session');
  assert.equal(says(asks('fast'), []), 'change the agent');
  assert.equal(says(asks('fast', true), pictures), 'take pictures, start a new session or change the agent');
});

/** @type {[string, object, object, import('../src/kanban-words.js').Room, boolean][]} */
const ADVISED = [
  ['four fifths of its window are taken', { context: { used: 160, window: 200 } }, {}, 'write', true],
  ['less is taken', { context: { used: 159, window: 200 } }, {}, 'write', false],
  ['it was shortened, though nobody tells its size', { shortened: 1 }, {}, 'write', true],
  ['nothing is told of it', {}, {}, 'write', false],
  ['the yw of the run cannot do it', { shortened: 1 }, { takes: ['agents'] }, 'write', false],
  ['words wait already', { shortened: 1 }, {}, 'waits', false],
  ['the run is over', { shortened: 1 }, {}, 'over', false],
];

for (const [what, session, over, room, isAdvised] of ADVISED) {
  test(`a new session is ${isAdvised ? '' : 'not '}advised where ${what}`, () => {
    assert.equal(isNewSessionAdvised(ground(told(over, { session })).run, room), isAdvised);
  });
}

test('a new session is not advised to a run that can have no more', () => {
  assert.equal(isNewSessionAdvised(ground(told({}, { count: 100, session: { shortened: 1 } })).run, 'write'), false);
});
