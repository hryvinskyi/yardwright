// @ts-check
/**
 * What can be said to the agent of a run, and what can be done about the words that wait to be heard.
 * Pure: nothing here reads or draws.
 */

import { tr, trAnyOf, trCount, trList } from './translate.js';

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
  return over > 0 ? trCount('This is {count} character longer than what is said at once.', 'This is {count} characters longer than what is said at once.', over) : '';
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
    ...(pictures.length > 0 ? [{ does: tr('take pictures'), part: tr('the picture') }] : []),
    ...(newSession ? [{ does: tr('start a new session'), part: tr('the new session') }] : []),
    ...(agents === null ? [] : [{ does: tr('have another agent go on'), part: tr('the other agent') }]),
    ...(forReviewer === null ? [] : [{ does: tr('review what waits'), part: tr('the review') }]),
    ...(back === null ? [] : [{ does: tr('go back'), part: tr('going back') }]),
  ];
  const lack = trAnyOf(lacks.map(({ does }) => does));
  const parts = trList(lacks.map(({ part }) => part));
  const toAgent = forReviewer === null;
  const why = toAgent
    ? tr('The yw that runs this is too old to {lack}, so the agent has not heard this.', { lack })
    : tr('The yw that runs this is too old to {lack}, so no reviewer has looked.', { lack });
  if (room === 'held') {
    return [
      why,
      toAgent
        ? tr('It waits for your answer first. Update yw there before you answer, and it hears this after the answer.')
        : tr('It waits for your answer first. Update yw there before you answer, and a reviewer looks once the pull request waits for you again.'),
      tr('If yw waits for the answer in a terminal, end that yw with Ctrl-C before the update, and start {command} there after it.', { command: `yw run watch ${key}` }),
      tr('You can also take this back.'),
    ].join(' ');
  }
  return isDriven
    ? [
      why,
      toAgent
        ? tr('The run stays on that yw until this piece of its work is over. Update yw there. Once the pull request waits for you, have it go on, and the agent hears this.')
        : tr('The run stays on that yw until this piece of its work is over. Update yw there. Once the pull request waits for you, have it go on, and a reviewer looks.'),
      tr('You can also take this back and say it again without {parts}.', { parts }),
    ].join(' ')
    : `${why} ${tr('Update it there, or take this back and say it again without {parts}.', { parts })}`;
}
