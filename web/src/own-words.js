// @ts-check
/**
 * A form that is answered by choices, by the person's own words, or by both. Where a choice stands for
 * those words, or a question offers none, the form is not sent while the field for them is blank: it
 * stays as it was filled and asks for them.
 */

import { tr } from './translate.js';

/** What the field for the person's own words asks for. */
const WANTED = tr('Write your own words here.');

/**
 * Whether `form` leaves something to the person's own words that they have not written.
 * @param {HTMLFormElement} form
 * @param {HTMLTextAreaElement} words
 * @returns {boolean}
 */
const lacksWords = (form, words) =>
  words.value.trim() === '' && (words.required || form.querySelector('input[type="radio"][value=""]:checked') !== null);

/**
 * Has every such form of the page ask for the words it lacks, those swapped in later too.
 * @param {Document} doc
 * @returns {void}
 */
export function mountOwnWords(doc) {
  doc.addEventListener('submit', (event) => {
    const form = event.target;
    const words = form instanceof HTMLFormElement ? form.querySelector('[data-own-words]') : null;
    if (!(form instanceof HTMLFormElement) || !(words instanceof HTMLTextAreaElement) || !lacksWords(form, words)) {
      return;
    }
    event.preventDefault();
    words.setCustomValidity(WANTED);
    words.reportValidity();
    // Another choice can do without the words, so any change lets the form be tried again.
    form.addEventListener('input', () => words.setCustomValidity(''), { once: true });
  });
}
