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
/** A pattern of the source, which may hold a quote that begins no string. It stands where a value does. */
const PATTERN = String.raw`(?<=(?:[(,=:[!&|?{};>]|\breturn)\s*)/(?![/*])(?:[^/\\[\n]|\\.|\[(?:[^\]\\\n]|\\.)*\])+/[a-z]*`;
const TOKEN = new RegExp(`${PATTERN}|(${STRING})`, 'g');
const CALL = new RegExp(String.raw`\btr(Of|With|Count)?\(\s*(?:(${STRING})(?:\s*,\s*(${STRING}))?)?`, 'g');

/**
 * Words that begin with a capital, a sentence, or several words beside a value. Words in small letters alone read
 * like the names of classes, and one of them before a value like a key.
 */
const PROSE = /^ ?[A-Z][a-z]+(?:$|[ ,.:…’'])|^ ?[AI] [a-z]|[a-z] [a-z]+[.?!:…]|[a-z]{2} [a-z]+ \$\{|\$\{[^}]*\} [a-z]{2,}(?:$|[ ,.:…])/;

/** What a person runs in a terminal, or a part of it. */
const COMMAND = /^(?: --|(?:yw|yw-server|git|ssh) )|&& git /;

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
  for (const [, literal] of rest.matchAll(TOKEN)) {
    const text = literal === undefined ? '' : textOf(literal);
    if (PROSE.test(text) && !COMMAND.test(text)) {
      found.outside.push(text);
    }
  }
  return found;
}
