// @ts-check
/**
 * What can be said to the agent of a run, and what can be done about the words that wait to be heard.
 * Pure: nothing here reads or draws.
 */

/** @typedef {import('./kanban-whose.js').RunClaim} RunClaim */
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
