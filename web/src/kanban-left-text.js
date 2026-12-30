// @ts-check
/** What a form says of the words and the files a person left in it before they opened it again. Pure. */

import { LOOK_FIRST, unansweredText } from './kanban-outcomes.js';
import { tr, trCount } from './translate.js';

/** @typedef {import('./kanban-requests.js').Ask} Ask */

/** What a person reads when a request got no answer and they changed the words since. */
const EARLIER_ONE = tr('No answer came when you sent an earlier version of this, so that one may be there already. Look before you send this one.');

const NOT_SENT = tr('You typed this earlier. It is not sent yet.');
const NOT_SAVED = tr('You typed this earlier. It is not saved yet.');

/** What did not become of the words of a form yet, where they are not to be sent. @type {Readonly<Partial<Record<Ask, string>>>} */
const NOT_YET = Object.freeze({
  edit: NOT_SAVED,
  'edit-note': NOT_SAVED,
  'note-run': NOT_SAVED,
  new: tr('You typed this earlier. It is not created yet.'),
});

/**
 * How a form was left.
 * @typedef {object} LeftForm
 * @property {boolean} hasWords whether words stand in it
 * @property {Pick<import('./kanban-drafts.js').Making, 'unheard' | 'whole'> | null} sent how the form was
 *   sent last, when it was
 * @property {boolean} changed whether the words are others than those sent then
 * @property {boolean} goesOn whether the person typed since they opened the form
 * @property {number} filesGone how many files were chosen in it and are not there any more
 */

/** @param {Ask} ask @param {LeftForm} form @returns {string} */
function standingText(ask, { hasWords, sent, changed, goesOn }) {
  if (!hasWords) {
    return '';
  }
  if (sent !== null && sent.unheard > 0) {
    return changed ? EARLIER_ONE : sent.whole ? unansweredText(ask) : LOOK_FIRST;
  }
  return goesOn ? '' : NOT_YET[ask] ?? NOT_SENT;
}

/** @param {number} gone @returns {string} */
function filesText(gone) {
  if (gone === 0) {
    return '';
  }
  return trCount(
    'The file you chose is not kept when you leave the page. Choose it again.',
    'The {count} files you chose are not kept when you leave the page. Choose them again.',
    gone,
  );
}

/**
 * What a person reads in a form of what they left in it; `''` when there is nothing to say of that.
 * @param {Ask} ask
 * @param {LeftForm} form
 * @returns {string}
 */
export const leftText = (ask, form) => [standingText(ask, form), filesText(form.filesGone)].filter((text) => text !== '').join(' ');
