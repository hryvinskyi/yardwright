// @ts-check
/** The slug a new project is proposed, made of its name. */

/** The most characters of a slug. */
export const LONGEST_SLUG = 32;

/** A mark that stands over or under a letter once the two are taken apart. */
const MARKS = /\p{M}/gu;

/** A letter or a digit that a slug cannot hold. */
const UNWRITABLE = /[^\p{ASCII}]/u;

/** Any letter or digit, of whatever script. */
const LETTERS = /[\p{L}\p{N}]/gu;

/**
 * The slug of a name; empty where some of its letters cannot be written in one, since the rest would name
 * something else.
 * @param {string} name
 * @returns {string}
 */
export function slugOf(name) {
  const plain = name.normalize('NFKD').replace(MARKS, '').toLowerCase();
  if ((plain.match(LETTERS) ?? []).some((letter) => UNWRITABLE.test(letter))) {
    return '';
  }
  const words = plain.replace(/['’]/g, '').split(/[^a-z0-9]+/).filter((word) => word !== '');
  return words.join('-').slice(0, LONGEST_SLUG).replace(/-$/, '');
}
