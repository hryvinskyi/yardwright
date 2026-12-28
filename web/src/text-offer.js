// @ts-check
/**
 * The list of a person's saved texts, for every field of a page they write several lines in. `@` and the
 * first letters of a name show the texts they can mean under the field; `Enter`, `Tab` or a press puts
 * one in place of its name, the arrows go through them, and `Escape` puts the list away for that name.
 * A text that is too long for the field is not put in: the browser would cut it. The focus stays in the
 * field all along, and to a screen reader the field is a box with a list.
 *
 * The list is a node of its own in the page or in the dialog the field is in, since everything beside an
 * open dialog is dead. It is there only while it is shown. A field with `data-no-texts` has none.
 */

import { keyAct, namesTyped, offeredFor, overBy, placeFor } from './text-at.js';

/** @typedef {import('./saved-texts.js').SavedText} SavedText */

const LIST_ID = 'text-offer';

/** What a field says of itself while its list is shown. */
const SAID = Object.freeze({ role: 'combobox', 'aria-expanded': 'true', 'aria-autocomplete': 'list', 'aria-controls': LIST_ID });

/** The first line of a text. @param {string} words */
const firstLine = (words) => words.split('\n', 1)[0] ?? '';

/** Whether two lists offer the same. @param {readonly SavedText[]} one @param {readonly SavedText[]} other */
const areSame = (one, other) => one.length === other.length
  && one.every(({ name, words }, index) => name === other[index]?.name && words === other[index]?.words);

/**
 * @param {Document} doc
 * @param {SavedText} text
 * @param {number} over by how many characters it is too long for the field
 * @param {number} index
 */
function rowOf(doc, { name, words }, over, index) {
  const row = doc.createElement('div');
  const unfit = over === 0 ? null : `Too long for this field by ${over} ${over === 1 ? 'character' : 'characters'}`;
  row.id = `${LIST_ID}-${index}`;
  row.setAttribute('role', 'option');
  row.setAttribute('aria-label', unfit === null ? name : `${name}. ${unfit}`);
  if (unfit !== null) {
    row.setAttribute('aria-disabled', 'true');
  }
  row.append(
    Object.assign(doc.createElement('b'), { textContent: name }),
    Object.assign(doc.createElement('small'), { textContent: unfit ?? firstLine(words) }),
  );
  return row;
}

/** What of the page is in sight: a phone's keyboard covers a part of the window. @param {Window} win */
function sightOf({ visualViewport, innerHeight }) {
  const top = visualViewport?.offsetTop ?? 0;
  return { top, bottom: top + (visualViewport?.height ?? innerHeight) };
}

/**
 * Puts words in place of what is typed from `at` to the caret, as typing does: one step back takes them
 * out again, and the field tells of it as of any input.
 * @param {HTMLTextAreaElement} field
 * @param {number} at
 * @param {string} words
 */
function putIn(field, at, words) {
  const caret = field.selectionStart;
  field.setSelectionRange(at, caret);
  if (!field.ownerDocument.execCommand('insertText', false, words)) {
    field.setRangeText(words, at, caret, 'end');
    field.dispatchEvent(new InputEvent('input', { bubbles: true, inputType: 'insertText', data: words }));
  }
}

/**
 * The list while it is shown.
 * @param {HTMLTextAreaElement} field
 * @param {number} at where the `@` of its name is
 * @param {(index: number) => void} take
 */
function shownList(field, at, take) {
  const doc = field.ownerDocument;
  const win = doc.defaultView ?? window;
  const box = doc.createElement('div');
  box.id = LIST_ID;
  box.className = 'offer';
  box.setAttribute('role', 'listbox');
  box.setAttribute('aria-label', 'Saved texts');
  let marked = 0;

  const place = () => {
    const stands = field.getBoundingClientRect();
    // Measured with all its rows, the list is scrolled back to its first one.
    const { scrollTop } = box;
    box.style.removeProperty('--offer-room');
    const { top, height } = placeFor(stands, sightOf(win), box.offsetHeight);
    box.style.setProperty('--offer-room', `${Math.floor(height)}px`);
    box.style.setProperty('--offer-top', `${Math.round(top)}px`);
    box.style.setProperty('--offer-left', `${Math.round(stands.left)}px`);
    box.style.setProperty('--offer-width', `${Math.round(stands.width)}px`);
    box.scrollTop = scrollTop;
  };

  /** @param {number} index */
  const mark = (index) => {
    marked = index;
    Array.from(box.children).forEach((row, one) => row.setAttribute('aria-selected', String(one === index)));
    box.children[index]?.scrollIntoView({ block: 'nearest' });
    field.setAttribute('aria-activedescendant', `${LIST_ID}-${index}`);
  };

  /** The row under the pointer. @param {Event} event */
  const rowAt = ({ target }) => Array.from(box.children).findIndex((row) => target instanceof Node && row.contains(target));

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
  Object.entries(SAID).forEach(([name, value]) => field.setAttribute(name, value));

  return {
    box,
    place,
    mark,
    marked: () => marked,
    /** @param {readonly SavedText[]} texts @param {number} index the one that is marked */
    fill(texts, index) {
      box.replaceChildren(...texts.map((text, row) => rowOf(doc, text, overBy(field, at, text.words), row)));
      place();
      mark(index);
    },
    remove() {
      box.remove();
      [...Object.keys(SAID), 'aria-activedescendant'].forEach((name) => field.removeAttribute(name));
    },
  };
}

/**
 * @typedef {object} Shown
 * @property {HTMLTextAreaElement} field
 * @property {number} at where the `@` of its name is
 * @property {string} typed
 * @property {readonly SavedText[]} texts those offered
 * @property {ReturnType<typeof shownList>} list
 * @property {MutationObserver} watch
 */

/**
 * @param {Document} doc
 * @param {Pick<import('./saved-texts.js').SavedTexts, 'known' | 'refresh' | 'outdated'>} saved
 * @returns {void}
 */
export function mountTextOffer(doc, saved) {
  const names = namesTyped();
  /** @type {Shown | null} */
  let shown = null;
  /** The name the texts were asked for last. @type {{ field: HTMLTextAreaElement, at: number } | null} */
  let asked = null;
  /** The key that closed the list, while it can be held still. @type {string | null} */
  let closing = null;

  const close = () => {
    shown?.watch.disconnect();
    shown?.list.remove();
    shown = null;
  };

  /** @param {number} index */
  const take = (index) => {
    const text = shown?.texts[index];
    if (shown === null || text === undefined || overBy(shown.field, shown.at, text.words) > 0) {
      return;
    }
    const { field, at } = shown;
    close();
    putIn(field, at, text.words);
    // The words can end with a name themselves.
    names.putAway(field);
    close();
  };

  /**
   * Shows the texts a name can mean, or none of them.
   * @param {HTMLTextAreaElement} field
   * @param {import('./text-at.js').TypedName} name
   */
  const show = (field, { at, typed }) => {
    const before = shown?.field === field && shown.at === at ? shown : null;
    const texts = offeredFor(saved.known(), typed);
    if (before?.typed === typed && areSame(before.texts, texts)) {
      before.list.place();
      return;
    }
    // The mark stays on its text while the name does, also when others come before it.
    const held = before?.typed === typed ? before.texts[before.list.marked()]?.name : undefined;
    if (before === null || texts.length === 0) {
      close();
    }
    if (texts.length === 0) {
      return;
    }
    const list = before?.list ?? shownList(field, at, take);
    const watch = before?.watch ?? new MutationObserver(() => {
      if (!field.isConnected || !list.box.isConnected) {
        close();
      }
    });
    if (before === null) {
      watch.observe(doc.body, { childList: true, subtree: true });
    }
    shown = { field, at, typed, texts, list, watch };
    list.fill(texts, Math.max(0, texts.findIndex(({ name }) => name === held)));
  };

  /** Looks at the name at the caret of a field. @param {HTMLTextAreaElement} field */
  const look = (field) => {
    const name = names.of(field);
    if (name === null) {
      asked = null;
      close();
      return;
    }
    if (asked?.field !== field || asked.at !== name.at) {
      asked = { field, at: name.at };
      saved.refresh().then(() => {
        // Only for who still stands at a name.
        const now = doc.activeElement === field ? names.of(field) : null;
        if (now !== null) {
          show(field, now);
        }
      });
    }
    show(field, name);
  };

  /** @param {Event} event */
  const lookAt = (event) => {
    const { target } = event;
    if (!(target instanceof HTMLTextAreaElement) || target.readOnly || 'noTexts' in target.dataset) {
      return;
    }
    if (event instanceof InputEvent && event.data?.endsWith('@')) {
      names.begun(target);
      asked = null;
    }
    look(target);
  };
  ['input', 'keyup', 'click'].forEach((type) => doc.addEventListener(type, lookAt));

  // Heard before the field, its form and its window: a key of the list is nobody else's.
  doc.addEventListener('keydown', (event) => {
    if (event.repeat && event.key === closing) {
      event.preventDefault();
      event.stopPropagation();
      return;
    }
    closing = null;
    if (shown === null) {
      return;
    }
    if (event.target !== shown.field) {
      close();
      return;
    }
    const act = keyAct(event, shown.list.marked(), shown.texts.length);
    if (act === null) {
      return;
    }
    event.preventDefault();
    event.stopPropagation();
    if (act.kind === 'mark') {
      shown.list.mark(act.index);
    } else if (act.kind === 'take') {
      take(act.index);
    } else {
      names.putAway(shown.field);
      close();
    }
    // Held a moment too long, the key would do in the field or to its window what it does there.
    closing = shown === null ? event.key : null;
  }, { capture: true });

  doc.addEventListener('focusout', (event) => {
    if (event.target === shown?.field) {
      close();
    }
  });
  // Another tab can have changed them meanwhile.
  doc.addEventListener('visibilitychange', () => {
    if (!doc.hidden) {
      asked = null;
      saved.outdated();
    }
  });
  // What the field stands in can scroll by itself while a name is typed: the list goes along until the
  // field is out of sight.
  doc.addEventListener('scroll', ({ target }) => {
    if (shown === null || target === shown.field || (target instanceof Element && !target.contains(shown.field))) {
      return;
    }
    const field = shown.field.getBoundingClientRect();
    const frame = target instanceof Element ? target.getBoundingClientRect() : sightOf(doc.defaultView ?? window);
    if (field.bottom <= frame.top || field.top >= frame.bottom) {
      close();
    } else {
      shown.list.place();
    }
  }, { capture: true, passive: true });
  doc.defaultView?.visualViewport?.addEventListener('resize', () => shown?.list.place());
  doc.defaultView?.addEventListener('resize', () => shown?.list.place());
}
