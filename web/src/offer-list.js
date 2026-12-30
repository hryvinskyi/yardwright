// @ts-check
/**
 * The list under a field a person writes in: what they can take in place of the name they type, words and
 * actions alike, and a line beneath that says something of them. The list is a node of its own
 * in the page or in the dialog the field is in, since everything beside an open dialog is dead. The focus
 * stays in the field all along, and to a screen reader the field is a box with a list while there is
 * something to take. The line is a status: nothing takes it.
 */

import { wordsAfter } from './repository-files.js';
import { overBy, placeFor } from './text-at.js';
import { trCount } from './translate.js';

const LIST_ID = 'text-offer';

/** What a field says of itself while there is something to take. */
const SAID = Object.freeze({ role: 'combobox', 'aria-expanded': 'true', 'aria-autocomplete': 'list', 'aria-controls': LIST_ID });

/**
 * One row of the list.
 * @typedef {object} Row
 * @property {string} key tells it from every other row
 * @property {string} name
 * @property {string} under what is shown under its name
 * @property {boolean} isWhole whether both are shown to their ends, on more lines where they are long
 * @property {string} label what it is called by who hears it
 * @property {string} words what is put in
 * @property {(() => void) | null} act what is done once they are; `null` where nothing more is
 * @property {boolean} goesOn whether there is more to take once they are put in
 */

/** The row of a saved text, with its first line. @param {import('./saved-texts.js').SavedText} text @returns {Row} */
export const textRow = ({ name, words }) => ({
  key: `text ${name}`, name, under: words.split('\n', 1)[0] ?? '', isWhole: false, label: name, words, act: null, goesOn: false,
});

/**
 * The row of a file, with its folder. Files of one name differ by the ends of their folders, so these are
 * shown whole.
 * @param {import('./repository-files.js').RepositoryFile} file
 * @param {string} before the character before the `@` that is replaced, if any
 * @returns {Row}
 */
export const fileRow = ({ path, name, folder }, before) => ({
  key: `file ${path}`, name, under: folder === '' ? path : folder, isWhole: true, label: path, words: wordsAfter(before, path), act: null, goesOn: false,
});

/** Whether two lists show the same rows. @param {readonly Row[]} one @param {readonly Row[]} other */
export const areSameRows = (one, other) => one.length === other.length
  && one.every(({ key, under, words }, index) => key === other[index]?.key && under === other[index]?.under && words === other[index]?.words);

/**
 * @param {Document} doc
 * @param {Row} row
 * @param {number} over by how many characters it is too long for the field
 * @param {number} index
 */
function drawn(doc, { name, under, isWhole, label }, over, index) {
  const row = doc.createElement('div');
  const unfit = over === 0 ? null : trCount('Too long for this field by 1 character', 'Too long for this field by {count} characters', over);
  row.id = `${LIST_ID}-${index}`;
  row.classList.toggle('is-whole', isWhole);
  row.setAttribute('role', 'option');
  row.setAttribute('aria-label', unfit === null ? label : `${label}. ${unfit}`);
  if (unfit !== null) {
    row.setAttribute('aria-disabled', 'true');
  }
  row.append(
    Object.assign(doc.createElement('b'), { textContent: name }),
    Object.assign(doc.createElement('small'), { textContent: unfit ?? under }),
  );
  return row;
}

/** What of the page is in sight: a phone's keyboard covers a part of the window. @param {Window} win */
export function sightOf({ visualViewport, innerHeight }) {
  const top = visualViewport?.offsetTop ?? 0;
  return { top, bottom: top + (visualViewport?.height ?? innerHeight) };
}

/** @typedef {ReturnType<typeof shownList>} ShownList */

/**
 * The list while it is shown.
 * @param {HTMLTextAreaElement} field
 * @param {string} label what the list is called
 * @param {number} at where the name that is typed begins
 * @param {(index: number) => void} take
 */
export function shownList(field, label, at, take) {
  const doc = field.ownerDocument;
  const win = doc.defaultView ?? window;
  const box = doc.createElement('div');
  box.className = 'offer';
  const list = doc.createElement('div');
  list.id = LIST_ID;
  list.className = 'offer__list';
  list.setAttribute('role', 'listbox');
  list.setAttribute('aria-label', label);
  const line = doc.createElement('p');
  line.className = 'offer__line';
  line.setAttribute('role', 'status');
  box.append(list, line);
  let marked = 0;

  const place = () => {
    const stands = field.getBoundingClientRect();
    // Measured with all its rows, the list is scrolled back to its first one.
    const { scrollTop } = list;
    box.style.removeProperty('--offer-room');
    const { top, height } = placeFor(stands, sightOf(win), box.offsetHeight);
    box.style.setProperty('--offer-room', `${Math.floor(height)}px`);
    box.style.setProperty('--offer-top', `${Math.round(top)}px`);
    box.style.setProperty('--offer-left', `${Math.round(stands.left)}px`);
    box.style.setProperty('--offer-width', `${Math.round(stands.width)}px`);
    list.scrollTop = scrollTop;
  };

  /** @param {number} index */
  const mark = (index) => {
    marked = index;
    Array.from(list.children).forEach((row, one) => row.setAttribute('aria-selected', String(one === index)));
    list.children[index]?.scrollIntoView({ block: 'nearest' });
    field.setAttribute('aria-activedescendant', `${LIST_ID}-${index}`);
  };

  const unsay = () => [...Object.keys(SAID), 'aria-activedescendant'].forEach((name) => field.removeAttribute(name));

  /** The row under the pointer. @param {Event} event */
  const rowAt = ({ target }) => Array.from(list.children).findIndex((row) => target instanceof Node && row.contains(target));

  // The focus stays in the field: without it the list would be gone before the press ends.
  box.addEventListener('mousedown', (event) => event.preventDefault());
  box.addEventListener('mousemove', (event) => {
    const index = rowAt(event);
    if (index !== -1 && index !== marked) {
      mark(index);
    }
  });
  box.addEventListener('click', (event) => {
    const index = rowAt(event);
    if (index !== -1) {
      take(index);
    }
  });

  (field.closest('dialog[open]') ?? doc.body).append(box);

  return {
    isThere: () => box.isConnected,
    place,
    mark,
    marked: () => marked,
    /** @param {readonly Row[]} rows @param {number} index the one that is marked @param {string} says the line beneath */
    fill(rows, index, says) {
      list.replaceChildren(...rows.map((row, one) => drawn(doc, row, overBy(field, at, row.words), one)));
      list.hidden = rows.length === 0;
      // Written again, the same words would be heard again.
      if (line.textContent !== says) {
        line.textContent = says;
      }
      place();
      if (rows.length === 0) {
        unsay();
        return;
      }
      Object.entries(SAID).forEach(([name, value]) => field.setAttribute(name, value));
      mark(index);
    },
    remove() {
      box.remove();
      unsay();
    },
  };
}
