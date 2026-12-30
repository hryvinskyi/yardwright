// @ts-check
/** The texts of a script of the pages, found in its source: those it has translated, and those it does not. */

import { transformSync } from 'esbuild';

/**
 * @typedef {object} Found
 * @property {string[]} texts the English texts by which the other languages know them
 * @property {string[]} counted those of them that depend on an amount
 * @property {string[]} unread the calls whose text is not written out in them
 * @property {string[]} outside what reads as a text for people and is not translated
 */

/** A string of the source as `esbuild` prints it. */
const STRING = String.raw`"(?:[^"\\\n]|\\.)*"|'(?:[^'\\\n]|\\.)*'|${'`(?:[^`\\\\]|\\\\.)*`'}`;
const CALL = new RegExp(String.raw`\btr(Of|With|Count)?\(\s*(?:(${STRING})(?:\s*,\s*(${STRING}))?)?`, 'g');

/**
 * Words in a row that begin with a capital or stand beside a value, or a sentence. Words in small letters alone
 * read like the names of classes.
 */
const PROSE = /^[A-Z][a-z]+(?:$|[ ,.:…’'])|^[AI] [a-z]|[a-z] [a-z]+[.?!:…]|[a-z]{2} \$\{|\$\{[^}]*\} [a-z]{2,}(?:$|[ ,.:…])/;

/** What a sign after a `\` stands for when it is not itself. */
const ESCAPED = new Map([['n', '\n'], ['t', '\t']]);

/** @param {string} literal @returns {string} */
const textOf = (literal) => literal.slice(1, -1).replace(/\\(u\{?([0-9a-fA-F]+)\}?|.)/g, (_, sign, code) => (
  code === undefined ? ESCAPED.get(sign) ?? sign : String.fromCodePoint(Number.parseInt(code, 16))
));

/** @param {string} source of a module @returns {Found} */
export function foundIn(source) {
  const { code } = transformSync(source, { loader: 'js', charset: 'utf8', legalComments: 'none' });
  /** @type {Found} */
  const found = { texts: [], counted: [], unread: [], outside: [] };
  const rest = code.replaceAll(CALL, (call, how, first, second) => {
    const literal = how === 'Count' || how === 'Of' ? second : first;
    if (literal === undefined || (literal.startsWith('`') && literal.includes('${'))) {
      found.unread.push(call);
      return '';
    }
    const text = how === 'Of' ? `${textOf(literal)} [${textOf(first)}]` : textOf(literal);
    found.texts.push(text);
    if (how === 'Count') {
      found.counted.push(text);
    }
    return '';
  });
  for (const [literal] of rest.matchAll(new RegExp(STRING, 'g'))) {
    if (PROSE.test(textOf(literal))) {
      found.outside.push(textOf(literal));
    }
  }
  return found;
}
