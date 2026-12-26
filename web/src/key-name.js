// @ts-check
/**
 * Which key was pressed, by the name the pages know it by. A letter key keeps its Latin letter when the
 * keyboard is set to an alphabet of another script, so a shortcut is on the same key for everybody.
 */

/** @param {Pick<KeyboardEvent, 'key' | 'code'>} event @returns {string} */
export function keyName({ key, code }) {
  const letter = /^\P{ASCII}$/u.test(key) ? /^Key([A-Z])$/.exec(code)?.[1] : undefined;
  if (letter === undefined) {
    return key;
  }
  return key === key.toLowerCase() ? letter.toLowerCase() : letter;
}

/** What a key pressed while a letter is composed has for its code, also where the composing ended just before it. */
const COMPOSING = 229;

/**
 * Whether a key was pressed to compose a letter, so that it means nothing else.
 * @param {Pick<KeyboardEvent, 'isComposing' | 'keyCode'>} event
 * @returns {boolean}
 */
export const isComposing = (event) => event.isComposing || event.keyCode === COMPOSING;

/** How the keys that are no letters are shown. @type {Readonly<Record<string, string>>} */
const SIGNS = Object.freeze({ ArrowUp: '↑', ArrowDown: '↓', ArrowLeft: '←', ArrowRight: '→', Escape: 'esc', Enter: '↵' });

/** A key as it is shown to a person. @param {string} name */
export const keySign = (name) => SIGNS[name] ?? name;
