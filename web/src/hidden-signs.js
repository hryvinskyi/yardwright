// @ts-check
/**
 * Signs that a person does not see in a text, or that change the order or the lines of those they do: the
 * ones that Unicode has a reader ignore, the separators of lines and paragraphs, and the marks of an
 * annotation. A text that has one may not read as it runs.
 */

const HIDDEN = /[\p{Default_Ignorable_Code_Point}\u2028\u2029\ufff9-\ufffb]/u;

/** One picture made of several signs, some of which would be hidden elsewhere; or a hidden sign. */
const PICTURE_OR_HIDDEN = new RegExp(
  `${/[0-9#*]\ufe0f\u20e3|\p{Extended_Pictographic}(?:\p{Emoji_Modifier}|[\ufe0e\ufe0f])?(?:\u200d\p{Extended_Pictographic}(?:\p{Emoji_Modifier}|\ufe0f)?)*/u.source}|(${HIDDEN.source})`,
  'gu',
);

/** @param {string} text */
export const hasHiddenSigns = (text) => HIDDEN.test(text);

/**
 * A text with every sign in sight: a hidden one is written as its number, such as `[U+202E]`. The signs that
 * make one picture stay as they are.
 * @param {string} text
 */
export const withSignsShown = (text) => text.replace(PICTURE_OR_HIDDEN, (found, /** @type {string | undefined} */ hidden) =>
  (hidden === undefined ? found : `[U+${(hidden.codePointAt(0) ?? 0).toString(16).toUpperCase().padStart(4, '0')}]`));
