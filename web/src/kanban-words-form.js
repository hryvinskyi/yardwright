// @ts-check
/**
 * What stands in the form of the words that are said to the agent of a run, held against the words that wait
 * to be heard: what of it is among them, what changes them, and what it begins with. Pure: nothing here reads
 * or draws.
 */

import { wishIn } from './kanban-tell-wish.js';
import { isSameWish } from './kanban-wishes.js';
import { tr } from './translate.js';

/** @typedef {import('./kanban-filled.js').Filled} Filled */
/** @typedef {import('./kanban-steps.js').WaitingWords} WaitingWords */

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
  if (!pictures && !back) {
    return '';
  }
  const alone = pictures
    ? back
      ? tr('This goes on its own, without their pictures, and the run does not go back with it.')
      : tr('This goes on its own, without their pictures.')
    : tr('This goes on its own, and the run does not go back with it.');
  return `${tr('The words you were changing do not wait any more.')} ${alone}`;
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
