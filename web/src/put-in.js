// @ts-check
/** Putting words into a field for the person who writes in it. */

/**
 * Puts words in place of a part of a field, as typing does: one step back takes them out again, and the
 * field tells of it as of any input. Without words that part goes. The field has the focus, and whoever
 * calls it knows that the words fit.
 * @param {HTMLTextAreaElement} field
 * @param {number} from
 * @param {number} to
 * @param {string} words
 * @returns {void}
 */
export function putIn(field, from, to, words) {
  if (from === to && words === '') {
    return;
  }
  const doc = field.ownerDocument;
  const { maxLength } = field;
  field.setSelectionRange(from, to);
  // Of a field that holds too much already, the browser would cut the words that go back into it.
  field.removeAttribute('maxlength');
  // Not every browser takes a selection out when it is given no words for it.
  const isPut = words === '' ? doc.execCommand('delete') : doc.execCommand('insertText', false, words);
  if (maxLength >= 0) {
    field.maxLength = maxLength;
  }
  if (!isPut) {
    field.setRangeText(words, from, to, 'end');
    field.dispatchEvent(new InputEvent('input', { bubbles: true, inputType: words === '' ? 'deleteContent' : 'insertText', data: words || null }));
  }
}
