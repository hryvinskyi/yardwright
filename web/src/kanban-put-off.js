// @ts-check
/**
 * Why words wait that the machine of a run saw and did not take, and what to do: words to its agent, a
 * request for a review, and words to go back by. Pure.
 */

import { BACK_PUT_OFF } from './kanban-back-words.js';
import { APART, FULL_OF_SESSIONS, UNKNOWN_WHY, isOfBack } from './kanban-wishes.js';
import { tr } from './translate.js';

/** @typedef {import('./kanban-wishes.js').Wish} Wish */
/** @typedef {import('./kanban-wishes.js').ReviewWish} ReviewWish */
/** @typedef {import('./kanban-steps.js').WaitingWords} WaitingWords */

/** Why a machine puts off words that go on from where the run is. @typedef {Exclude<import('./kanban-wishes.js').WhyPutOff, import('./kanban-wishes.js').WhyNotBack>} WhyNotNow */

/** The agents that were asked for by a name, in the middle of a sentence. @param {Pick<Wish, 'agents'>} asked */
const profileIn = ({ agents }) => agents?.profile ?? null;

/** That the machine has the agents no more that were asked for. @param {Pick<Wish, 'agents'>} asked */
function gone(asked) {
  const name = profileIn(asked);
  return name === null ? tr('This machine has no usual agents any more.') : tr('This machine has no agents called “{name}” any more.', { name });
}

/**
 * Why a machine did not take words, and what to do.
 * @type {Readonly<Record<WhyNotNow, (wish: Wish) => string>>}
 */
const PUT_OFF = Object.freeze({
  no_agents: (wish) => `${gone(wish)} ${tr('Choose others, or take it back.')}`,
  not_ready: (wish) => {
    const name = profileIn(wish);
    const who = name === null ? tr('The usual agents of this machine cannot work now') : tr('The agents called “{name}” cannot work on this machine now', { name });
    return tr('{who}: their program is not ready there. Get it ready, choose others, or take it back.', { who });
  },
  too_many_sessions: () => tr('{full}, so the agent has not heard this. Change it to go on in the same session, or take it back.', { full: FULL_OF_SESSIONS }),
  branches_apart: () => `${APART} ${tr('Take this back, and say it again.')}`,
  other: () => `${UNKNOWN_WHY} ${tr('Change it, or take it back.')}`,
});

/** Which reviewer cannot look, as the beginning of a sentence. @param {ReviewWish} asked @returns {string} */
function whoCannotLook(asked) {
  if (asked.agents === null) {
    return tr('The reviewer of the run cannot work on this machine now');
  }
  const name = profileIn(asked);
  return name === null ? tr('The usual reviewer of this machine cannot work now') : tr('The reviewer of the agents called “{name}” cannot work on this machine now', { name });
}

/**
 * Why a machine did not have a reviewer look, and what to do. A request for a review is not changed: it is
 * taken back, and another one is made.
 * @type {Readonly<Record<WhyNotNow, (asked: ReviewWish) => string>>}
 */
const REVIEW_PUT_OFF = Object.freeze({
  no_agents: (asked) => `${gone(asked)} ${tr('Take this back, and ask another reviewer.')}`,
  not_ready: (asked) => tr('{who}: its program is not ready there. Get it ready, or take this back and ask another reviewer.', { who: whoCannotLook(asked) }),
  too_many_sessions: () => tr('{full}, so no reviewer looks at it. Take this back.', { full: FULL_OF_SESSIONS }),
  branches_apart: () => `${APART} ${tr('Take this back, and tell the agent what to work on. Then ask again.')}`,
  other: () => `${UNKNOWN_WHY} ${tr('Take it back, and ask again.')}`,
});

/**
 * Why words wait that their machine saw and did not take; `null` when it did not say so of these, or when
 * they cannot be changed now.
 * @param {import('./kanban-wishes.js').RunWishes['putOff']} putOff
 * @param {Pick<WaitingWords, 'key' | 'wish' | 'forReviewer' | 'back'>} words
 * @param {import('./kanban-words.js').RoomOfWords} room
 * @param {string} run its key
 * @returns {string | null}
 */
export function putOffWords(putOff, { key, wish, forReviewer, back }, room, run) {
  if (putOff === null || putOff.key !== key || (room !== 'waits' && room !== 'rests')) {
    return null;
  }
  if (back !== null) {
    return BACK_PUT_OFF[putOff.why](run);
  }
  const why = isOfBack(putOff.why) ? 'other' : putOff.why;
  return forReviewer === null ? PUT_OFF[why](wish) : REVIEW_PUT_OFF[why](forReviewer);
}
