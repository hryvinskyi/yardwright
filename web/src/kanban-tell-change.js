// @ts-check
/**
 * How what a person typed for the agent of a run stands beside what waits for the run: whether the form is
 * there, whether it changes the words that wait, and what is said of what was typed and is not sent. Pure:
 * the page only draws what is decided here.
 */

import { wishIn } from './kanban-tell-wish.js';
import { NO_WISH, isSameWish } from './kanban-wishes.js';
import { chosenFor, isChangeOf, isSaid, notAmong, typedBeside } from './kanban-words-form.js';
import { isTooLate, roomOfWords, roomToSay } from './kanban-words.js';
import { tr } from './translate.js';

/** @typedef {import('./kanban-steps.js').WaitingWords} WaitingWords */
/** @typedef {import('./kanban-wishes.js').Wish} Wish */
/** @typedef {import('./kanban-words.js').Room} Room */
/** @typedef {import('./kanban-attaching.js').Chosen} Chosen */

/** A picture that was chosen, and the name the server knows it by. @typedef {Pick<Chosen, 'key' | 'name' | 'file'>} Picture */

/**
 * A change of words that was begun, in this turn of the form: every sending begins another turn.
 * @typedef {{ words: WaitingWords, turn: number }} Changing
 */

/**
 * @typedef {object} Given
 * @property {Pick<import('./kanban-item.js').Run, 'standing' | 'ended'>} run
 * @property {import('./kanban-whose.js').RunClaim} claim
 * @property {WaitingWords | null} words what waits for the run
 * @property {import('./kanban-filled.js').Filled} typed what stands in the form
 * @property {readonly Picture[]} files the pictures chosen in it
 * @property {number} gone how many were chosen on an earlier page
 * @property {Changing | null} changing the change that was begun
 * @property {number} turn the turn of the form
 * @property {boolean} isSending whether the form is on its way
 */

/**
 * What was typed and is not sent.
 * @typedef {{ text: string, wish: Wish, pictures: readonly Picture[], why: string }} Unsent
 */

/**
 * @typedef {object} Stand
 * @property {Room} room what the person can do about saying something
 * @property {{ words: WaitingWords, room: import('./kanban-words.js').RoomOfWords } | null} waiting what waits
 *   for the run, and what there is to do about it
 * @property {WaitingWords | null} own the words that wait for the agent; a request for a review has nothing
 *   of what stands in the form
 * @property {boolean} writes whether the form is there
 * @property {boolean} isChanging whether it changes words
 * @property {Changing | null} goesOn the change that goes on from here
 * @property {boolean} isSaid whether what stands in the form waits already, so that the form is emptied
 * @property {Unsent | null} unsent
 * @property {boolean} canPutAway whether it is the person who puts away what is not sent
 */

/** Why what was typed is not sent while a request for a review waits. */
const UNSENT_BESIDE_REVIEW = tr('This is not sent. It is back in the form once the reviewer has looked, or when you take the request back.');

/** Why what was typed is not sent, and how it goes. @type {Readonly<Record<Exclude<Room, 'write'>, string>>} */
const UNSENT = Object.freeze({
  waits: tr('This is not sent. Change what waits, and it is added to it.'),
  held: tr('This is not sent. Once the agent has its answer, it can be added to what waits.'),
  rests: tr('This is not sent. Change what waits, and it is added to it.'),
  taken: tr('This is not sent. It is back in the form once the agent has the words above.'),
  asks: tr('This is not sent. It is back in the form once the agent has its answer.'),
  unheard: tr('The run ended before this was sent.'),
  gone: tr('This is not sent. The run has no claim on the item any more, so its agent would not hear it.'),
  over: tr('The run ended before this was sent.'),
});

/** What cannot be sent with words to go back by. */
const NOT_WITH_BACK = tr('A new session or other agents cannot be asked for together with going back.');

/**
 * The same, where a new session or other agents were chosen and what waits has the run go back: only the
 * words are added to that.
 * @type {typeof UNSENT}
 */
const UNSENT_BESIDE_BACK = Object.freeze({
  ...UNSENT,
  waits: `${tr('This is not sent. Change what waits, and its words are added to it.')} ${NOT_WITH_BACK}`,
  held: `${tr('This is not sent. Once the agent has its answer, its words can be added to what waits.')} ${NOT_WITH_BACK}`,
  rests: `${tr('This is not sent. Change what waits, and its words are added to it.')} ${NOT_WITH_BACK}`,
});

/** Whether words can still be changed and have the run go back. @param {Pick<WaitingWords, 'taken' | 'back'> | null} words */
export const isToGoBack = (words) => words !== null && !words.taken && words.back !== null;

/**
 * Whether what was chosen cannot go with the words that wait.
 * @param {Pick<WaitingWords, 'taken' | 'back'> | null} words
 * @param {Wish} wish
 */
const isBesideBack = (words, wish) => isToGoBack(words) && !isSameWish(wish, NO_WISH);

/** @param {Given} given @returns {Stand} */
export function standOf({ run, claim, words, typed, files, gone, changing, turn, isSending }) {
  const own = words?.forReviewer === null ? words : null;
  const waiting = words === null ? null : { words, room: roomOfWords(run, words, claim) };
  const room = waiting?.room ?? roomToSay(run, claim);
  // Words that came from another place are not the ones the person has read and changes.
  const isOutrun = changing !== null && words !== null && words.key !== changing.words.key;
  const isChanging = changing !== null && changing.turn === turn && !isOutrun;
  const writes = room === 'write' || (words !== null && !isTooLate(room) && room !== 'held' && isChanging);
  const chosen = chosenFor(typed, files, gone, own);
  const isChange = isChanging && (words === null || (own !== null && isChangeOf(typed, chosen, own)));
  // A change left on an earlier visit goes on where it was left.
  const isLeft = own !== null && !isChanging && !isSending && isChangeOf(typed, chosen, own);
  const kept = isOutrun ? null : changing;
  return {
    room,
    waiting,
    own,
    writes,
    isChanging,
    goesOn: isLeft ? { words: own, turn } : kept,
    isSaid: !isSending && own !== null && isSaid(typed, chosen, own),
    unsent: writes ? null : unsentOf({ room, words, own, typed, files, isChange }),
    canPutAway: words === null && isTooLate(room),
  };
}

/**
 * What is not sent while there is no form; `null` when nothing was typed or chosen.
 * @param {Pick<Given, 'words' | 'typed' | 'files'> & Pick<Stand, 'room' | 'own'> & { isChange: boolean }} given
 *   `isChange` is whether it changes the words that wait
 * @returns {Unsent | null}
 */
function unsentOf({ room, words, own, typed, files, isChange }) {
  const text = isChange ? typed.text('text') : typedBeside(typed, own);
  const pictures = notAmong(files, own);
  if (room === 'write' || (text === '' && pictures.length === 0)) {
    return null;
  }
  const wish = wishIn(typed);
  if (own === null && words !== null && !isTooLate(room)) {
    return { text, wish, pictures, why: UNSENT_BESIDE_REVIEW };
  }
  // A change that was begun goes on once the agent has its answer.
  const stays = isChange && room === 'held' ? 'asks' : room;
  return { text, wish, pictures, why: (isBesideBack(own, wish) ? UNSENT_BESIDE_BACK : UNSENT)[stays] };
}

/**
 * That a change of words leaves out what was chosen in the form before, since they have the run go back;
 * `''` when nothing is left out by that.
 * @param {Pick<WaitingWords, 'taken' | 'back'> | null} words the words it changes
 * @param {Wish} wish what was chosen
 * @returns {string}
 */
export const leftOutOfBack = (words, wish) => (isBesideBack(words, wish)
  ? tr('A new session or other agents do not go with going back, so that is left out.')
  : '');
