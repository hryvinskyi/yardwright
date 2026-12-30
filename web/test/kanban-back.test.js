import assert from 'node:assert/strict';
import { test } from 'node:test';

import { backAskOf, formOfBack } from '../src/kanban-back.js';
import { filledWith } from '../src/kanban-filled.js';
import { putOffWords } from '../src/kanban-put-off.js';
import { changeOf } from '../src/kanban-requests.js';
import { NO_WISH, runWishes } from '../src/kanban-wishes.js';
import { oldYwText } from '../src/kanban-words.js';
import { RUN, goneBack, itemRun, standing, stepsOf, text, turn } from './kanban-sample.js';

/** @typedef {import('../src/kanban-item.js').Run} Run */
/** @typedef {import('../src/kanban-runs.js').RunState} RunState */
/** @typedef {import('../src/kanban-turns.js').Place} Place */
/** @typedef {Parameters<typeof backAskOf>[1]} Words */

/** @type {(number: number) => Place} */
const afterTurn = (number) => ({ kind: 'turn', number });
/** @type {(number: number) => Place} */
const beforeReturn = (number) => ({ kind: 'return', number });

const LEFT = { leftTalk: true, leftWork: true };
const TAKES = runWishes({ list: [{ number: 1 }], takes: ['back'] }, '$');
const FULL = runWishes({ list: Array.from({ length: 100 }, (_, at) => ({ number: at + 1 })), takes: ['back'] }, '$');

/** Words that wait for the agent, a request for a review, and words to go back by. */
const WORDS = { taken: false, forReviewer: null, back: null };
const REVIEW = { ...WORDS, forReviewer: { agents: null } };
/** @param {Place} to */
const goingTo = (to) => ({ ...WORDS, back: { to, files: true } });

/** A run that waits with its pull request after three turns, and can go back. @param {Partial<Run>} [over] */
const waiting = (over = {}) => itemRun({ wishes: TAKES, turns: [turn(1), turn(2), turn(3)], ...over });

const WHY_LATER = /^You can go back once nothing else waits for the run\.$/;

/** @type {[string, Run, Words, number[] | RegExp | null, number[]?, import('../src/kanban-whose.js').RunClaim?][]} */
const OFFERED = [
  ['from every turn but the last', waiting(), null, [1, 2]],
  ['while the agent works too', waiting({ standing: standing({ state: 'implementing' }) }), null, [1, 2]],
  ['from the last turn in force, once turns after it are set aside', waiting({ turns: [turn(1), turn(2, LEFT), turn(3, LEFT)], returns: [goneBack(1, afterTurn(1), 3)] }), null, [1, 2, 3], [1]],
  ['from no turn, when there was only one', waiting({ turns: [turn(1)] }), null, null],
  ['not where the yw of the run cannot do it', waiting({ wishes: runWishes({ list: [], takes: ['review'] }, '$') }), null, null],
  ['not once the run is over', waiting({ ended: new Date(0) }), null, null],
  ['not while the agent waits for an answer', waiting({ standing: standing({ state: 'waiting_for_answer' }) }), null, null],
  ['not once the run lost its claim', waiting(), null, null, [], 'lost'],
  ['later, while words rest beside the pull request', waiting(), WORDS, WHY_LATER],
  ['later, while a review is asked for', waiting(), REVIEW, WHY_LATER],
  ['later, while words are given to the agent', waiting({ standing: standing({ state: 'implementing' }) }), { ...WORDS, taken: true }, WHY_LATER],
  ['not twice: what waits goes back already', waiting(), goingTo(afterTurn(1)), null],
];

for (const [what, run, words, expected, returns = [], claim = 'stands'] of OFFERED) {
  test(`going back is offered ${what}`, () => {
    const ask = backAskOf(run, words, claim);
    if (expected instanceof RegExp) {
      assert.match(ask?.kind === 'later' ? ask.why : '', expected);
    } else {
      assert.deepEqual(ask?.kind === 'can' ? [[...ask.turns], [...ask.returns]] : null, expected === null ? null : [expected, returns]);
    }
  });
}

/** What the form says of a place. @param {Partial<Parameters<typeof formOfBack>[0]>} over */
const says = (over) => formOfBack({ run: waiting(), claim: 'stands', tended: 'unknown', words: null, steps: [], place: afterTurn(1), withFiles: false, ...over });

const NEW = 'A new session begins. Its agent is told what was said and done up to there, and not what was said after it.';
const SAME = 'The same talk goes on. The agent remembers it up to there, and not what was said after it.';
const FORGETS = 'The agent does not remember what was said after it.';
const FILES = [
  'The files become again what they were there. That is a new commit when it changes anything, and the work of now stays in the history of the branch.',
  'What git does not keep is not touched.',
];
const NO_FILES = 'The files stay as they are now, with all the work in them.';
const GOES_ON = 'Sending this also has the run go on.';
const TWO = '2 later answers of the agent are set aside. They stay in the steps, and you can go back to them the same way.';
const ONE = '1 later answer of the agent is set aside. It stays in the steps, and you can go back to it the same way.';

test('the form says what the agent remembers, how much is set aside, what the files become, and that the run goes on', () => {
  assert.deepEqual(says({}).says, [NEW, TWO, NO_FILES, GOES_ON]);
  assert.deepEqual(says({ place: afterTurn(2), withFiles: true }).says, [NEW, ONE, ...FILES, GOES_ON]);
});

/** @type {[string, Partial<Run>, Place, string][]} */
const MEMORY = [
  ['the last answer of an earlier session', { turns: [turn(1), turn(2), turn(3, { session: 2 })] }, afterTurn(2), SAME],
  ['an answer with others after it in its session, set aside or not', { turns: [turn(1), turn(2, LEFT), turn(3, { session: 2 })] }, afterTurn(1), NEW],
  ['where it was before a return, by the answer that was last then', {
    turns: [turn(1), turn(2, LEFT), turn(3, { session: 2 })], returns: [goneBack(1, afterTurn(1), 2)],
  }, beforeReturn(1), SAME],
  ['a place whose answer the run does not tell of', { turns: [turn(9)], returns: [goneBack(1, afterTurn(2), 8)] }, beforeReturn(1), FORGETS],
  ['the last answer of the session that an agent is at work in now', {
    standing: standing({ state: 'implementing' }), turns: [turn(1), turn(2, { session: 2, ...LEFT })],
    agentSession: { number: 1, agent: { program: 'Some Agent', model: null, effort: null }, profile: null, context: null, shortened: 0, beganAt: new Date(0) },
  }, afterTurn(1), FORGETS],
];

for (const [what, over, place, expected] of MEMORY) {
  test(`what the agent remembers is said for ${what}`, () => {
    assert.equal(says({ run: waiting(over), place }).says[0], expected);
  });
}

/** @type {[string, Partial<Run>, Place, string][]} */
const ASIDE = [
  ['turns set aside before are not counted again', { turns: [turn(1), turn(2, LEFT), turn(3)] }, afterTurn(1), ONE],
  ['an answer with nothing left in force after it', { turns: [turn(1), turn(2, LEFT)] }, afterTurn(1), 'What came after it is set aside already.'],
  ['an answer that is set aside itself', { turns: [turn(1), turn(2, LEFT), turn(3)] }, afterTurn(2), 'What came after it is set aside. It stays in the steps, and you can go back to it the same way.'],
  ['where the run was before a return', { turns: [turn(1), turn(2, LEFT), turn(3)], returns: [goneBack(1, afterTurn(1), 2)] }, beforeReturn(1), 'What came after you went back is set aside, and what you had set aside then counts again. All of it stays in the steps.'],
];

for (const [what, over, place, expected] of ASIDE) {
  test(`what is set aside is said for: ${what}`, () => {
    assert.equal(says({ run: waiting(over), place }).says[1], expected);
  });
}

test('nothing is said to be set aside after an answer that none came after', () => {
  const withoutItsWork = waiting({ turns: [turn(1), turn(2, { leftWork: true })] });
  const said = says({ run: withoutItsWork, place: afterTurn(2) }).says;
  assert.equal(said[0], SAME);
  assert.ok(!said.some((words) => words.includes('set aside')), said.join(' '));
});

/** @type {[string, Partial<Parameters<typeof formOfBack>[0]>, string, boolean][]} */
const WHEN = [
  ['the pull request waits', {}, GOES_ON, true],
  ['the agent works', { run: waiting({ standing: standing({ state: 'implementing' }) }) }, 'The run goes back once it is done with what it does now. What it does until then is set aside too.', false],
  ['the machine held it up', { run: waiting({ standing: standing({ state: 'waiting_for_person', heldUp: true }) }) }, 'The run stands still now. It goes back once you have it go on.', false],
  ['nothing works on it', { run: waiting({ standing: standing({ state: 'implementing' }) }), tended: 'resting' }, 'The run stands still now. It goes back once you have it go on.', false],
];

for (const [when, over, expected, goesOn] of WHEN) {
  test(`when the run goes back is said while ${when}`, () => {
    const form = says(over);
    assert.deepEqual([form.says.at(-1), form.goesOn], [expected, goesOn]);
  });
}

const DROPPED = 'What you said last is dropped, since the agent has not worked on it. Say it again here if it still holds.';

/** @type {[string, string, Partial<Parameters<typeof formOfBack>[0]>, boolean][]} */
const UNWORKED = [
  ['words that no answer came after', '1 2 3 t', {}, true],
  ['words the agent answered', '1 2 t 3', {}, false],
  ['words the agent works on now, which it answers first', '1 2 3 t', { run: waiting({ standing: standing({ state: 'implementing' }) }) }, false],
  ['a request for a review, which is not for the agent', '1 2 3 r', {}, false],
  ['the words of a return that no answer came after', '1 2 3 b w', {}, true],
  ['words that an earlier return dropped already', '1 2 t b w 3', {}, false],
  ['the steps of a session that others came after', '1 2 t', {}, false],
];

for (const [what, drawn, over, expected] of UNWORKED) {
  test(`words that a return drops are told of, as for ${what}`, () => {
    /** @type {Readonly<Record<string, object>>} */
    const bodies = {
      t: { kind: 'told', forReviewer: null, back: null },
      r: { kind: 'told', forReviewer: { agents: null }, back: null },
      b: { kind: 'told', forReviewer: null, back: { to: afterTurn(1), files: true } },
      w: { kind: 'went_back' },
    };
    const marks = drawn.split(' ');
    const steps = stepsOf(...marks.map((mark) => bodies[mark] ?? { kind: 'said', text: text('So'), review: null }))
      .map((step, at) => ({ ...step, turn: Number(marks[at]) || null }));
    assert.equal(says({ ...over, steps }).says.includes(DROPPED), expected);
  });
}

test('the files are not to be had once work of others came in, which is said, and the talk still is', () => {
  const moved = { run: waiting({ turns: [turn(1, { canBring: false }), turn(2)], returns: [goneBack(1, afterTurn(1), 2, false)] }), withFiles: true };
  for (const place of [afterTurn(1), beforeReturn(1)]) {
    const form = says({ ...moved, place });
    assert.equal(form.whyNoFiles, 'Work of others came into the branch since, or its base was written anew. That would be lost if the files came back.');
    assert.equal(form.stops, null);
    assert.ok(form.says.includes(NO_FILES), 'a tick from before is not told of');
  }
  assert.equal(says({}).whyNoFiles, null);
});

/** @type {[string, Partial<Parameters<typeof formOfBack>[0]>, RegExp | null][]} */
const STOPS = [
  ['nothing', {}, null],
  ['a place the run does not name any more', { place: afterTurn(9) }, /^The run does not name this place any more/],
  ['a return the run does not name any more', { place: beforeReturn(9) }, /^The run does not name this place any more/],
  ['a run that is over', { run: waiting({ ended: new Date(0) }) }, /^The run is over/],
  ['a run that is gone from the item', { run: null }, /^The run is over/],
  ['a run without its claim', { claim: 'lost' }, /^The run has no claim on the item any more/],
  ['a question of the agent', { run: waiting({ standing: standing({ state: 'waiting_for_answer' }) }) }, /^The agent asked you something/],
  ['a yw that cannot do it any more', { run: waiting({ wishes: runWishes({ list: [], takes: [] }, '$') }) }, /^The yw that runs this cannot go back/],
  ['words that came to wait meanwhile', { words: WORDS }, /^Something else waits for the run/],
  ['a run with all its sessions, where a new one would begin', { run: waiting({ wishes: FULL }) }, /^This run has had 100 sessions, the most it can have/],
  ['nothing in such a run, where the same talk goes on', { run: waiting({ wishes: FULL, turns: [turn(1), turn(2), turn(3, { session: 2 })] }), place: afterTurn(2) }, null],
  ['nothing, where the same request is there and is sent again', { words: goingTo(afterTurn(1)) }, null],
];

for (const [what, over, expected] of STOPS) {
  test(`what stops the form: ${what}`, () => {
    const { stops } = says(over);
    if (expected === null) {
      assert.equal(stops, null);
    } else {
      assert.match(stops ?? '', expected);
    }
  });
}

test('the place is told by its time, by its session where there are several, and by how its answer begins', () => {
  const answered = stepsOf({ kind: 'said', text: text('\n  I round **once**.\nAll of it.'), review: null }, { kind: 'said', text: text(`So${'o'.repeat(200)}`), review: null })
    .map((step, at) => ({ ...step, turn: at + 1 }));
  /** @type {import('../src/kanban-context.js').AgentSession} */
  const session = { number: 1, agent: { program: 'Some Agent', model: null, effort: null }, profile: null, context: null, shortened: 0, beganAt: new Date(0) };
  const several = { sessions: [session, { ...session, number: 2 }], sessionNames: new Map([[1, 'The totals']]), returns: [goneBack(1, afterTurn(1), 1)] };
  assert.deepEqual(says({ steps: answered }).where, { at: turn(1).at, session: null, begins: 'I round **once**.' });
  const { where } = says({ steps: answered, run: waiting(several), place: afterTurn(2) });
  assert.deepEqual([where.session, where.begins.length, where.begins.endsWith('…')], ['The totals', 121, true]);
  assert.equal(says({ steps: answered, run: waiting(several), place: beforeReturn(1) }).where.begins, 'I round **once**.');
  assert.equal(says({ steps: [] }).where.begins, '', 'the step is not read yet');
});

/** @type {[string, [string, string][], object][]} */
const SENT = [
  ['the turn, and that the files come too', [['to', 'turn 4'], ['files', 'yes']], { turn: 4, files: true }],
  ['the return, and that the files stay', [['to', 'return 2']], { return: 2, files: false }],
];

for (const [what, entries, back] of SENT) {
  test(`a request to go back names ${what}`, () => {
    assert.deepEqual(changeOf('go-back', { id: 7, label: '#7' }, filledWith([['run', RUN], ['text', 'Round once.'], ...entries]), []), {
      makes: true, method: 'PUT', path: `/runs/${RUN}/words`, body: { text: 'Round once.', wish: { back } },
    });
  });
}

/** @type {[string, RegExp][]} */
const PUT_OFF = [
  ['file_in_the_way', new RegExp(`^A file that git does not keep lies where one of the files goes, so nothing was changed\\. On that machine, yw run log ${RUN} names it\\. Move it away`)],
  ['submodule_moved', new RegExp(`^A submodule was at another commit there or holds changes of its own, .*so nothing was changed\\. On that machine, yw run log ${RUN} names it\\. .*without the files\\.$`)],
  ['tree_locked', new RegExp(`^A git works in the worktree of the run, .*so nothing was changed\\. On that machine, yw run log ${RUN} names it\\. Remove the lock once no git works there, or take this back\\.$`)],
  ['commit_gone', /^The commit that held those files is not on this machine any more\. .*without the files\.$/],
  ['others_came_in', /^Work of others came into the branch.*without the files\.$/],
  ['no_agents', /^The agents that would go on from there are not on this machine any more\./],
  ['not_ready', /^The agents that would go on from there cannot work on this machine now: their program is not ready there\./],
  ['too_many_sessions', /^This run has had 100 sessions, .*from there a new one would begin\./],
  ['branches_apart', /^The run has work beside what the pull request shows\./],
  ['the_moon_is_full', /did not say why in words this page knows\. Take it back/],
];

for (const [why, expected] of PUT_OFF) {
  test(`words to go back by that the machine put off say why and what to do: ${why}`, () => {
    const { putOff } = runWishes({ list: [], takes: ['back'], put_off: { key: 'w-1', why } }, '$');
    assert.match(putOffWords(putOff, { key: 'w-1', wish: NO_WISH, ...goingTo(afterTurn(4)) }, 'rests', RUN) ?? '', expected);
  });
}

test('words to go back by that wait for a newer yw say so of going back', () => {
  const told = oldYwText({ pictures: [], wish: NO_WISH, ...goingTo(afterTurn(4)) }, 'rests', { key: RUN, isDriven: false });
  assert.match(told, /too old to go back, .*say it again without going back\.$/);
});
