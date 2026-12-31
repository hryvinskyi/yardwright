import assert from 'node:assert/strict';
import { test } from 'node:test';

import { filledWith } from '../src/kanban-filled.js';
import { leftOutOfBack, standOf } from '../src/kanban-tell-change.js';
import { wishEntries } from '../src/kanban-tell-wish.js';
import { NO_WISH } from '../src/kanban-wishes.js';
import { itemRun, standing } from './kanban-sample.js';

/** @typedef {import('../src/kanban-steps.js').WaitingWords} WaitingWords */
/** @typedef {import('../src/kanban-runs.js').RunState} RunState */
/** @typedef {Parameters<typeof standOf>[0]} Given */

/** Words of the viewer that wait. @type {WaitingWords} */
const WORDS = {
  key: 'w-1', text: 'Keep the button.', saidAt: new Date(0), taken: false, pictures: [], wish: NO_WISH, forReviewer: null, back: null, picturesNotTaken: false,
};
/** @type {WaitingWords} */
const REVIEW = { ...WORDS, forReviewer: { agents: null } };
/** @type {WaitingWords} */
const BACK = { ...WORDS, back: { to: { kind: 'turn', number: 1 }, files: true } };
/** @type {WaitingWords} */
const TAKEN = { ...WORDS, taken: true };

/** The turn of the form in which all of this happens. */
const TURN = 2;

/** What stands in the form: words of their own, or a change of the words `insteadOf`. @param {string} text @param {string} [insteadOf] */
const typed = (text, insteadOf = '') => filledWith([['instead_of', insteadOf], ['text', text], ...wishEntries(NO_WISH)]);

const BESIDE = typed('And the label.');
const CHANGED = typed('Keep the old button.', 'w-1');

/** Words of their own, and a new session or other agents chosen with them. @param {import('../src/kanban-wishes.js').Wish} wish */
const asking = (wish) => filledWith([['instead_of', ''], ['text', 'And the label.'], ...wishEntries(wish)]);
const ANEW = { newSession: true, agents: null };
const OTHERS = { newSession: false, agents: { profile: 'fast' } };

/** @param {WaitingWords} words @param {number} [turn] the turn of the form in which their change was begun */
const changeOf = (words, turn = TURN) => ({ words, turn });

/**
 * How things stand between a form and a run at work, with nothing typed and nothing waiting unless told otherwise.
 * @param {Partial<Given> & { state?: RunState, ended?: boolean }} over
 */
const stand = ({ state = 'implementing', ended = false, ...over }) => standOf({
  run: itemRun({ standing: standing({ state }), ended: ended ? new Date(0) : null }),
  claim: 'stands', words: null, typed: filledWith([]), files: [], gone: 0, changing: null, turn: TURN, isSending: false, ...over,
});

/** @type {[string, Parameters<typeof stand>[0], boolean, string | null][]} */
const STANDS = [
  ['nothing waits', { typed: BESIDE }, true, null],
  ['words wait, and nothing was typed beside them', { words: WORDS }, false, null],
  ['words wait', { words: WORDS, typed: BESIDE }, false, 'This is not sent. Change what waits, and it is added to it.'],
  ['words wait, and other agents were chosen', { words: WORDS, typed: asking(OTHERS) }, false, 'This is not sent. Change what waits, and it is added to it.'],
  ['words rest beside the pull request', { state: 'waiting_for_person', words: WORDS, typed: BESIDE }, false, 'This is not sent. Change what waits, and it is added to it.'],
  ['words wait for the answer to the agent', { state: 'waiting_for_answer', words: WORDS, typed: BESIDE }, false, 'This is not sent. Once the agent has its answer, it can be added to what waits.'],
  ['the agent is given the words', { words: TAKEN, typed: BESIDE }, false, 'This is not sent. It is back in the form once the agent has the words above.'],
  ['the agent asks something', { state: 'waiting_for_answer', typed: BESIDE }, false, 'This is not sent. It is back in the form once the agent has its answer.'],
  ['the run ended before its words were heard', { ended: true, words: WORDS, typed: BESIDE }, false, 'The run ended before this was sent.'],
  ['the run ended', { ended: true, typed: BESIDE }, false, 'The run ended before this was sent.'],
  ['the run lost its claim', { state: 'waiting_for_person', claim: 'lost', typed: BESIDE }, false, 'This is not sent. The run has no claim on the item any more, so its agent would not hear it.'],
  ['a request for a review waits', { state: 'waiting_for_person', words: REVIEW, typed: BESIDE }, false, 'This is not sent. It is back in the form once the reviewer has looked, or when you take the request back.'],
  ['the run ended before a reviewer looked', { ended: true, words: REVIEW, typed: BESIDE }, false, 'The run ended before this was sent.'],
  ['words are changed', { words: WORDS, typed: CHANGED, changing: changeOf(WORDS) }, true, null],
  ['words are changed that the agent is given now', { words: TAKEN, typed: CHANGED, changing: changeOf(WORDS) }, true, null],
  ['words are changed that the agent has heard', { typed: CHANGED, changing: changeOf(WORDS) }, true, null],
  ['words are changed, and the agent asks something', { state: 'waiting_for_answer', words: WORDS, typed: CHANGED, changing: changeOf(WORDS) }, false, 'This is not sent. It is back in the form once the agent has its answer.'],
  ['words are changed, and others came in their place', { words: { ...WORDS, key: 'w-2', text: 'Drop it.' }, typed: CHANGED, changing: changeOf(WORDS) }, false, 'This is not sent. Change what waits, and it is added to it.'],
  ['a change was sent', { words: { ...WORDS, text: 'Keep the old button.' }, changing: changeOf(WORDS, TURN - 1) }, false, null],
  ['the run is to go back', { state: 'waiting_for_person', words: BACK, typed: BESIDE }, false, 'This is not sent. Change what waits, and it is added to it.'],
  ['the run is to go back, and a new session was chosen', { state: 'waiting_for_person', words: BACK, typed: asking(ANEW) }, false, 'This is not sent. Change what waits, and its words are added to it. A new session or other agents cannot be asked for together with going back.'],
  ['the run is to go back once it did its part, and other agents were chosen', { words: BACK, typed: asking(OTHERS) }, false, 'This is not sent. Change what waits, and its words are added to it. A new session or other agents cannot be asked for together with going back.'],
  ['the run is to go back after the answer to its agent, and a new session was chosen', { state: 'waiting_for_answer', words: BACK, typed: asking(ANEW) }, false, 'This is not sent. Once the agent has its answer, its words can be added to what waits. A new session or other agents cannot be asked for together with going back.'],
];

for (const [when, given, writes, why] of STANDS) {
  test(`${writes ? 'the form is there' : 'there is no form, and what was typed is ' + (why === null ? 'not spoken of' : 'told of')}, when ${when}`, () => {
    const { writes: isForm, unsent } = stand(given);
    assert.deepEqual([isForm, unsent?.why ?? null], [writes, why]);
  });
}

test('what is not sent is told whole: its text, what was chosen with it, and its pictures without those that wait already', () => {
  const files = ['p-1', null].map((file, at) => ({ key: `c-${at}`, name: `${at}.png`, file }));
  const words = { ...WORDS, pictures: [{ key: 'p-1', name: '0.png', size: 1 }] };
  const { unsent } = stand({ words, typed: asking(ANEW), files });
  assert.deepEqual([unsent?.text, unsent?.wish, unsent?.pictures.map(({ name }) => name)], ['And the label.', ANEW, ['1.png']]);
  assert.deepEqual(stand({ words, files }).unsent?.pictures.length, 1, 'a picture alone is told of too');
});

/** @type {[string, Parameters<typeof stand>[0], string | null][]} */
const CHANGES = [
  ['a change left on an earlier visit goes on', { words: WORDS, typed: CHANGED }, 'w-1'],
  ['a change that is being sent is not begun again', { words: WORDS, typed: CHANGED, isSending: true }, null],
  ['what was typed beside the words begins no change', { words: WORDS, typed: BESIDE }, null],
  ['nothing in a request for a review is changed', { words: REVIEW, typed: CHANGED }, null],
  ['a change goes on while its words wait', { words: WORDS, changing: changeOf(WORDS) }, 'w-1'],
  ['a change ends when other words came', { words: { ...WORDS, key: 'w-2' }, changing: changeOf(WORDS) }, null],
];

for (const [what, given, key] of CHANGES) {
  test(what, () => {
    assert.equal(stand(given).goesOn?.words.key ?? null, key);
  });
}

test('what was typed is put away by its person only where nothing waits and nobody will hear it', () => {
  assert.equal(stand({ ended: true, typed: BESIDE }).canPutAway, true);
  assert.equal(stand({ ended: true, words: WORDS, typed: BESIDE }).canPutAway, false, 'the words that wait are put away first');
  assert.equal(stand({ state: 'waiting_for_answer', typed: BESIDE }).canPutAway, false);
});

test('a form is emptied once what stands in it waits for the agent, and not while it is sent', () => {
  const same = typed('Keep the button.');
  assert.equal(stand({ words: WORDS, typed: same }).isSaid, true);
  assert.equal(stand({ words: WORDS, typed: same, isSending: true }).isSaid, false);
  assert.equal(stand({ words: REVIEW, typed: same }).isSaid, false, 'the reviewer was asked that, and not the agent');
});

test('a change of words to go back by says what was chosen before and does not go with them', () => {
  const says = 'A new session or other agents do not go with going back, so that is left out.';
  assert.deepEqual([leftOutOfBack(BACK, ANEW), leftOutOfBack(BACK, OTHERS)], [says, says]);
  assert.equal(leftOutOfBack(BACK, NO_WISH), '');
  assert.equal(leftOutOfBack(WORDS, ANEW), '', 'with other words it goes');
  assert.equal(leftOutOfBack({ ...BACK, taken: true }, ANEW), '', 'what is typed goes on its own, with what was chosen');
});
