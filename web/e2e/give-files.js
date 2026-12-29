// @ts-check
/** Files given to a place of a page as a person gives them: dropped on it or pasted into it. */

/** A picture of one dot. */
export const DOT = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==', 'base64');

/**
 * Gives files to an element as a drop on it or a paste into it would.
 * @param {import('@playwright/test').Locator} target
 * @param {'drop' | 'paste'} way
 * @param {{ files?: string[], text?: string }} given the names of pictures, and a text beside them
 * @returns {Promise<boolean>} whether the page kept the browser from doing its own thing
 */
export const give = (target, way, { files = [], text = '' }) => target.evaluate((element, [way, dot, names, words]) => {
  const bytes = Uint8Array.from(atob(dot), (character) => character.charCodeAt(0));
  const data = new DataTransfer();
  names.forEach((name) => data.items.add(new File([bytes], name, { type: 'image/png' })));
  if (words !== '') {
    data.setData('text/plain', words);
  }
  const event = way === 'paste'
    ? new ClipboardEvent('paste', { clipboardData: data, bubbles: true, cancelable: true })
    : new DragEvent('drop', { dataTransfer: data, bubbles: true, cancelable: true });
  if (way === 'drop') {
    element.dispatchEvent(new DragEvent('dragover', { dataTransfer: data, bubbles: true, cancelable: true }));
  }
  return !element.dispatchEvent(event);
}, /** @type {const} */ ([way, DOT.toString('base64'), files, text]));
