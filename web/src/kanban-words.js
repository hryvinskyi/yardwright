// @ts-check
/**
 * What can be said to the agent of a run, and what can be done about the words that wait to be heard.
 * Pure: nothing here reads or draws.
 */

import { wishIn } from './kanban-tell-wish.js';
import { isSameWish } from './kanban-wishes.js';

/** @typedef {import('./kanban-whose.js').RunClaim} RunClaim */
/** @typedef {import('./kanban-filled.js').Filled} Filled */
/** @typedef {import('./kanban-steps.js').WaitingWords} WaitingWords */

/** The most characters that are said at once. */
export const LONGEST = 8000;

/**
 * That a text is longer than what is said at once, and by how much; `''` when it is not.
 * @param {string} text
 * @returns {string}
 */
export function tooLongText(text) {
  const over = Array.from(text).length - LONGEST;
  return over > 0 ? `This is ${over} ${over === 1 ? 'character' : 'characters'} longer than what is said at once.` : '';
}

/**
 * What a person can do about saying something: write it, change or take back what waits, only take it
 * back while the agent asks, have a run that rests go on with it, wait until it is heard, put away what a
 * run that is over never heard, or nothing, while the agent asks, once the run is over, and once it is
 * gone: it waits for its person and goes on only under its claim, which stands no longer.
 * @typedef {'write' | 'waits' | 'held' | 'rests' | 'taken' | 'unheard' | 'gone' | 'asks' | 'over'} Room
 */

/** The rooms of words that wait. @typedef {Exclude<Room, 'write' | 'asks' | 'over'>} RoomOfWords */

/** The rooms while nothing waits. @typedef {'write' | 'asks' | 'gone' | 'over'} RoomToSay */

/** Whether an agent will never hear what it did not hear yet. @param {Room} room */
export const isTooLate = (room) => room === 'unheard' || room === 'gone' || room === 'over';

/**
 * Whether a run waits for its person and cannot go on any more. One that left its pull request to them
 * needs the claim it worked under; one that asks something claims the item again with its answer, unless
 * the item is closed.
 * @param {import('./kanban-runs.js').Standing} standing
 * @param {RunClaim} claim
 * @returns {boolean}
 */
const isGone = ({ state }, claim) => (state === 'waiting_for_person' && claim !== 'stands')
  || (state === 'waiting_for_answer' && claim === 'closed');

/**
 * What there is to do while nothing waits. An agent that waits for an answer hears that and nothing else.
 * @param {Pick<import('./kanban-item.js').Run, 'standing' | 'ended'>} run
 * @param {RunClaim} claim
 * @returns {RoomToSay}
 */
export function roomToSay({ standing, ended }, claim) {
  if (ended !== null) {
    return 'over';
  }
  if (isGone(standing, claim)) {
    return 'gone';
  }
  return standing.state === 'waiting_for_answer' ? 'asks' : 'write';
}

/**
 * What there is to do about words that wait to be heard.
 * @param {Pick<import('./kanban-item.js').Run, 'standing' | 'ended'>} run
 * @param {Pick<WaitingWords, 'taken'>} words
 * @param {RunClaim} claim
 * @returns {RoomOfWords}
 */
export function roomOfWords({ standing, ended }, { taken }, claim) {
  if (ended !== null) {
    return 'unheard';
  }
  if (taken) {
    return 'taken';
  }
  if (isGone(standing, claim)) {
    return 'gone';
  }
  if (standing.state === 'waiting_for_answer') {
    return 'held';
  }
  return standing.state === 'waiting_for_person' ? 'rests' : 'waits';
}

/**
 * Whether words wait because the yw that came for them does not take all that goes with them, and a newer
 * one would still be given them.
 * @param {RoomOfWords} room
 * @param {Pick<WaitingWords, 'picturesNotTaken'>} words
 */
export const isKeptFromOldYw = (room, { picturesNotTaken }) => picturesNotTaken && room !== 'taken' && !isTooLate(room);

/** Things in one sentence, the last of them after `word`. @param {readonly string[]} parts @param {'or' | 'and'} word */
const listed = (parts, word) => (parts.length < 2 ? parts.join('') : `${parts.slice(0, -1).join(', ')} ${word} ${parts.at(-1)}`);

/**
 * What to do about words that wait for a newer yw. A process keeps the yw it began with, also after an
 * update, and to stop a run that has no pull request yet ends it: a run at work hears the words once it did
 * its part and goes on in a new process. Words that were changed keep what else was asked for with them, so
 * a way without the update is to say them anew. A yw that waits for an answer in a terminal and is ended
 * leaves nobody there to go on with it, until another waits.
 * @param {Pick<WaitingWords, 'pictures' | 'wish' | 'forReviewer' | 'back'>} words
 * @param {RoomOfWords} room
 * @param {{ key: string, isDriven: boolean }} run its key, and whether a process is at it
 * @returns {string}
 */
export function oldYwText({ pictures, wish: { newSession, agents }, forReviewer, back }, room, { key, isDriven }) {
  const lacks = [
    ...(pictures.length > 0 ? [{ does: 'take pictures', part: 'the picture' }] : []),
    ...(newSession ? [{ does: 'start a new session', part: 'the new session' }] : []),
    ...(agents === null ? [] : [{ does: 'have another agent go on', part: 'the other agent' }]),
    ...(forReviewer === null ? [] : [{ does: 'review what waits', part: 'the review' }]),
    ...(back === null ? [] : [{ does: 'go back', part: 'going back' }]),
  ];
  const why = `The yw that runs this is too old to ${listed(lacks.map(({ does }) => does), 'or')}, so ${forReviewer === null ? 'the agent has not heard this' : 'no reviewer has looked'}.`;
  const anew = `say it again without ${listed(lacks.map(({ part }) => part), 'and')}`;
  if (room === 'held') {
    return `${why} It waits for your answer first. Update yw there before you answer, and ${forReviewer === null ? 'it hears this after the answer' : 'a reviewer looks once the pull request waits for you again'}. If yw waits for the answer in a terminal, end that yw with Ctrl-C before the update, and start yw run watch ${key} there after it. You can also take this back.`;
  }
  return isDriven
    ? `${why} The run stays on that yw until this piece of its work is over. Update yw there. Once the pull request waits for you, have it go on, and ${forReviewer === null ? 'the agent hears this' : 'a reviewer looks'}. You can also take this back and ${anew}.`
    : `${why} Update it there, or take this back and ${anew}.`;
}

/**
 * The names of the pictures that stand in a form, as the server knows them: those of the words it changes
 * that were left in it, and those chosen in it, `null` for one the server does not have yet.
 * @param {Filled} typed
 * @param {readonly (string | null)[]} chosen
 */
const picturesIn = (typed, chosen) => [...typed.all('picture'), ...chosen];

/** Whether words have a picture. @param {Pick<WaitingWords, 'pictures'>} words @returns {(name: string | null) => boolean} */
const has = ({ pictures }) => (name) => pictures.some(({ key }) => key === name);

/**
 * The pictures chosen in a form, by the names the server knows them by, `null` for one it does not have.
 * One chosen on an earlier page and not kept is among them in a change of words that still wait: nobody sent
 * that change, or these words would be others by now.
 * @param {Filled} typed
 * @param {readonly { file: string | null }[]} files those chosen now
 * @param {number} gone how many were chosen on an earlier page
 * @param {Pick<WaitingWords, 'key'> | null} words the words that wait
 * @returns {readonly (string | null)[]}
 */
export const chosenFor = (typed, files, gone, words) => [
  ...files.map(({ file }) => file),
  ...(words !== null && typed.text('instead_of') === words.key ? Array.from({ length: gone }, () => null) : []),
];

/**
 * The chosen pictures that the words that wait do not have.
 * @template {{ file: string | null }} F
 * @param {readonly F[]} files
 * @param {Pick<WaitingWords, 'pictures'> | null} words
 * @returns {readonly F[]}
 */
export const notAmong = (files, words) => files.filter(({ file }) => words === null || !has(words)(file));

/**
 * Whether what stands in a form is among the words that wait: the same text, the same asked for with it, and
 * no picture that they do not have. A change of these very words is among them only with all of their
 * pictures. Of other words they may have more: those sent without an answer, whose pictures a reload took
 * out of the form.
 * @param {Filled} typed
 * @param {readonly (string | null)[]} chosen the pictures chosen in the form, by the names the server knows them by
 * @param {Pick<WaitingWords, 'key' | 'text' | 'pictures' | 'wish'>} words
 * @returns {boolean}
 */
export function isSaid(typed, chosen, words) {
  const pictures = picturesIn(typed, chosen);
  return typed.text('text') === words.text
    && isSameWish(wishIn(typed), words.wish)
    && pictures.every(has(words))
    && (typed.text('instead_of') !== words.key || pictures.length === words.pictures.length);
}

/**
 * Whether what stands in a form changes the words that wait: their text, or only their pictures or what is
 * asked for with them. A form without any of these of its own changes nothing.
 * @param {Filled} typed
 * @param {readonly (string | null)[]} chosen as `isSaid` is given them
 * @param {Pick<WaitingWords, 'key' | 'text' | 'pictures' | 'wish'>} words
 * @returns {boolean}
 */
export const isChangeOf = (typed, chosen, words) => typed.text('instead_of') === words.key
  && (typed.text('text') !== '' || !picturesIn(typed, chosen).every(has(words)) || !isSameWish(wishIn(typed), words.wish))
  && !isSaid(typed, chosen, words);

/**
 * The pictures a form begins with, by their keys: those of the words it changes, or those left of them where
 * the change was begun before. A change of words that wait no longer names the pictures it had.
 * @param {Filled} typed
 * @param {Pick<WaitingWords, 'key' | 'pictures'> | null} words the words it changes
 * @returns {readonly string[]}
 */
export const heldOf = (typed, words) => (words === null || typed.text('instead_of') === words.key
  ? typed.all('picture')
  : words.pictures.map(({ key }) => key));

/**
 * The pictures of the words a form changes that go with it again. Those of words the agent has, or that wait
 * no longer, belong to these: they `stayBehind` while the form is sent on its own.
 * @param {readonly string[]} held those that were not taken out of the form, by their keys
 * @param {Pick<WaitingWords, 'taken' | 'pictures'> | null} words the words it changes
 * @returns {{ kept: readonly import('./kanban-steps.js').WordPicture[], stayBehind: boolean }}
 */
export function picturesOf(held, words) {
  const isFree = words !== null && !words.taken;
  return {
    kept: isFree ? words.pictures.filter(({ key }) => held.includes(key)) : [],
    stayBehind: !isFree && held.length > 0,
  };
}

/**
 * That a change goes on its own, since the words it is of wait no longer, and what of them does not go with
 * it; `''` when nothing of theirs is lost by that.
 * @param {{ pictures: boolean, back: boolean }} lost whether they have pictures, and whether the run was to
 *   go back with them
 * @returns {string}
 */
export function aloneText({ pictures, back }) {
  const without = `${pictures ? ', without their pictures' : ''}${back ? ', and the run does not go back with it' : ''}`;
  return without === '' ? '' : `The words you were changing do not wait any more. This goes on its own${without}.`;
}

/**
 * The text that was typed and is not among the words that wait: neither those words, nor how they are being
 * changed.
 * @param {Filled} typed
 * @param {Pick<WaitingWords, 'key' | 'text'> | null} words
 * @returns {string} `''` when there is none
 */
export function typedBeside(typed, words) {
  const text = typed.text('text');
  return words !== null && (text === words.text || typed.text('instead_of') === words.key) ? '' : text;
}

/**
 * What the form begins with: what was typed into it, after the words it changes when it was typed
 * beside them.
 * @param {Filled} typed
 * @param {Pick<WaitingWords, 'key' | 'text'> | null} words the words it changes
 * @returns {string}
 */
export function startOf(typed, words) {
  const beside = typedBeside(typed, words);
  return words === null || beside === '' ? typed.text('text') || words?.text || '' : `${words.text}\n\n${beside}`;
}
