// @ts-check
/**
 * What a person calls by its name while they write: a sign and the first letters of the name. After `@`,
 * where a saved text or a file is called, it can go on as a path does. What of a field is such a name, which
 * texts it can mean and whether they fit in the field, what a key does to their list, and where the list
 * stands. Pure, so a test reaches it without a page.
 */

import { isComposing } from './key-name.js';
import { nameAsKept } from './saved-texts.js';

/** What a word of a name is made of. */
const OF_WORD = String.raw`[\p{Alphabetic}\p{N}\p{M}_-]`;
/** What joins the words of a path: a name can have it anywhere, at its end while the path is being typed. */
const JOINT = '[./]';
const NAME = new RegExp(`^(?:${OF_WORD}|${JOINT})*$`, 'u');
/** After the caret a joint carries the name on only with a word behind it: without one it ends a sentence. */
const GOES_ON = new RegExp(`^${JOINT}*${OF_WORD}`, 'u');

/** What an `@` that calls a text stands after, where it does not begin the field. An address has a letter there. */
const BEFORE = /[\s([{<"'«“„‘‹`]/;

/** A name typed in a field: where its `@` is, and what follows it up to the caret. @typedef {{ at: number, typed: string }} TypedName */

/** What a field holds. @typedef {Pick<HTMLTextAreaElement, 'value' | 'selectionStart' | 'selectionEnd'>} Typed */

/**
 * The name that ends at the caret.
 * @param {string} value
 * @param {number} caret
 * @returns {TypedName | null}
 */
export function nameAt(value, caret) {
  const at = value.lastIndexOf('@', caret - 1);
  if (at === -1 || at >= caret || (at > 0 && !BEFORE.test(value.charAt(at - 1)))) {
    return null;
  }
  const typed = value.slice(at + 1, caret);
  return NAME.test(typed) && !GOES_ON.test(value.slice(caret)) ? { at, typed } : null;
}

/**
 * The names at the carets of a page's fields, but for one whose list was put away: it stays so until its
 * sign is gone, or a list was put away elsewhere.
 * @param {string} [sign] the character a name begins with
 * @param {typeof nameAt} [at] which name ends at a caret
 */
export function namesTyped(sign = '@', at = nameAt) {
  /** @type {{ field: Typed, at: number } | null} */
  let away = null;
  /** @param {Typed} field */
  const under = (field) => (field.selectionStart === field.selectionEnd ? at(field.value, field.selectionStart) : null);
  return {
    /** @param {Typed} field @returns {TypedName | null} */
    of(field) {
      if (away !== null && away.field.value.charAt(away.at) !== sign) {
        away = null;
      }
      const name = under(field);
      return away !== null && away.field === field && away.at === name?.at ? null : name;
    },

    /** Offers nothing more for the name at the caret. @param {Typed} field */
    putAway(field) {
      const name = under(field);
      if (name !== null) {
        away = { field, at: name.at };
      }
    },

    /** A new sign was typed at the caret: a list put away there was that of the one before. @param {Typed} field */
    begun(field) {
      if (away?.field === field && away.at === under(field)?.at) {
        away = null;
      }
    },
  };
}

/**
 * The texts a typed name can mean: those whose names begin with it, then those that have it in them.
 * @template {{ name: string }} T
 * @param {readonly T[]} texts by name
 * @param {string} typed
 * @returns {readonly T[]}
 */
export function offeredFor(texts, typed) {
  const sought = nameAsKept(typed);
  /** @param {T} text */
  const place = ({ name }) => nameAsKept(name).indexOf(sought);
  return [...texts.filter((text) => place(text) === 0), ...texts.filter((text) => place(text) > 0)];
}

/**
 * By how many characters a field would hold too much with `words` in place of what is typed from `at` to
 * the caret; 0 when they fit.
 * @param {Pick<HTMLTextAreaElement, 'value' | 'selectionStart' | 'maxLength'>} field
 * @param {number} at
 * @param {string} words
 */
export function overBy({ value, selectionStart, maxLength }, at, words) {
  const length = value.length - (selectionStart - at) + words.length;
  return maxLength < 0 ? 0 : Math.max(0, length - maxLength);
}

/** What a key does to the list. @typedef {{ kind: 'mark' | 'take', index: number } | { kind: 'put-away' }} KeyAct */

/** @type {Readonly<Record<string, (index: number, count: number) => KeyAct>>} */
const ACTS = {
  ArrowDown: (index, count) => ({ kind: 'mark', index: (index + 1) % count }),
  ArrowUp: (index, count) => ({ kind: 'mark', index: (index + count - 1) % count }),
  Enter: (index) => ({ kind: 'take', index }),
  Tab: (index) => ({ kind: 'take', index }),
  Escape: () => ({ kind: 'put-away' }),
};

/**
 * What a key does to a list of `count` texts with the one at `index` marked; `null` for a key that is
 * the field's, as every key held with another one and every key that composes a letter is. While there is
 * no text the only key of the list is the one that puts it away.
 * @param {Pick<KeyboardEvent, 'key' | 'keyCode' | 'metaKey' | 'ctrlKey' | 'shiftKey' | 'altKey' | 'isComposing'>} event
 * @param {number} index
 * @param {number} count
 * @returns {KeyAct | null}
 */
export function keyAct(event, index, count) {
  if (event.metaKey || event.ctrlKey || event.altKey || event.shiftKey || isComposing(event)) {
    return null;
  }
  if (count === 0 && event.key !== 'Escape') {
    return null;
  }
  return Object.hasOwn(ACTS, event.key) ? ACTS[event.key]?.(index, count) ?? null : null;
}

/** What the list leaves free between itself and the field, and at the edges of the window, in pixels. */
const GAP = 4;
const EDGE = 8;

/** Room for some rows: the list stands under the field wherever there is as much. */
const ROOMY = 200;

/** Room for less than two rows is none. */
const NARROW = 96;

/**
 * Where the list stands, and how high it can be. Its side does not depend on how many texts it has, so it
 * does not jump while the name is typed.
 * @param {{ top: number, bottom: number }} field
 * @param {{ top: number, bottom: number }} view what of the page is in sight, a phone's keyboard left out
 * @param {number} wanted how high the list is with all its texts
 * @returns {{ top: number, height: number }}
 */
export function placeFor(field, view, wanted) {
  const under = view.bottom - EDGE - (field.bottom + GAP);
  const above = field.top - GAP - (view.top + EDGE);
  if (Math.max(under, above) < NARROW) {
    const height = Math.min(wanted, view.bottom - view.top - 2 * EDGE);
    return { top: view.bottom - EDGE - height, height };
  }
  if (under >= ROOMY || under >= above) {
    return { top: field.bottom + GAP, height: Math.min(wanted, under) };
  }
  const height = Math.min(wanted, above);
  return { top: field.top - GAP - height, height };
}
