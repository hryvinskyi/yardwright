// @ts-check
/**
 * Web addresses in typed words: where one begins and ends, which may be a link, and whether the words of a
 * link name another place than the one it leads to. Pure: it draws nothing.
 */

/** @typedef {import('./kanban-references.js').LinkedText} LinkedText */

/** What an address gives back to the sentence when it ends, as the server has it. */
const ENDINGS = new Set('.,;:!?\'"');
const BRACKETS = Object.freeze([['(', ')'], ['[', ']'], ['{', '}']]);

const SCHEME = /^https?:\/\//i;

/** An address as the server finds it: from its scheme to the next space. */
const TYPED = /https?:\/\/\P{White_Space}*/giu;

/** Signs that nobody sees. */
const UNSEEN = /\p{Default_Ignorable_Code_Point}/gu;

/** Signs that have letters read in another order than they were typed. */
const REORDERS = /[\u202d\u202e]/;

/**
 * The places in words where a host may be named: after `http:` or `https:`, with whatever slashes a browser
 * would read there, from its `www.`, after slashes that no name stands before, or before a path. A name after
 * any other `/` is a part of a path. Each run of letters or slashes is read a fixed number of times, so that
 * no words make the reading slow.
 */
const NAMED = /https?:[/\\]*([^\s/?#\\]+)|(?<![\p{L}\p{N}])(www\.[^\s/?#\\]+)|(?<![\p{L}\p{M}\p{N}._/\\-])[/\\]{2,}([^\s/?#\\]+)|(?<![\p{L}\p{M}\p{N}._/-])([\p{L}\p{M}\p{N}._-]+(?::\d+)?)\//giu;

/** Whether words begin with an address. @param {string} words */
export const beginsAsAddress = (words) => SCHEME.test(words);

/** Whether an address may be a link: a web address, without spaces, that a browser can read. @param {string} address */
export const isWebAddress = (address) => SCHEME.test(address) && !/\s|\]\(/.test(address) && URL.canParse(address);

/**
 * An address without what belongs to the sentence around it.
 * @param {string} address
 * @returns {string}
 */
export function withoutEnding(address) {
  const spare = new Map(BRACKETS.map(([open = '', close = '']) => [close, address.split(close).length - address.split(open).length]));
  let end = address.length;
  for (;;) {
    const last = address.charAt(end - 1);
    const unopened = spare.get(last) ?? 0;
    if (!ENDINGS.has(last) && unopened <= 0) {
      return address.slice(0, end);
    }
    spare.set(last, unopened - 1);
    end -= 1;
  }
}

/**
 * A typed text with its web addresses as links, as the server finds them. What else the server links, such
 * as the number of an item, takes what only it knows and stays text here.
 * @param {string} text
 * @returns {LinkedText}
 */
export function withAddresses(text) {
  /** @type {LinkedText[number][]} */
  const pieces = [];
  let done = 0;
  /** @param {number} end */
  const leaveUpTo = (end) => {
    if (done < end) {
      pieces.push({ text: text.slice(done, end), link: null });
    }
  };
  for (const { 0: found, index } of text.matchAll(TYPED)) {
    const address = withoutEnding(found);
    if (address.replace(SCHEME, '') !== '') {
      leaveUpTo(index);
      pieces.push({ text: address, link: { href: address, outside: true } });
      done = index + address.length;
    }
  }
  leaveUpTo(text.length);
  return pieces;
}

/** The hosts that words name, as they are typed. @param {string} words @returns {readonly string[]} */
const hostsIn = (words) => Array.from(words.matchAll(NAMED)).flatMap(([, afterScheme, fromWww, afterSlashes, beforePath]) => {
  const name = (afterSlashes ?? beforePath ?? '').replace(/^[._-]+/, '');
  const host = withoutEnding(afterScheme ?? fromWww ?? (/\.[\p{L}\p{N}]/u.test(name) ? name : ''));
  return host === '' ? [] : [host];
});

/** The host of an address; `null` when no browser can read it. @param {string} address */
const hostOf = (address) => (URL.canParse(address) ? new URL(address).host : null);

/**
 * Whether the words of a link may be taken for another place than the one it leads to: they name another
 * host, or are read in another order than they were typed. A name with a point counts as no host when nothing
 * tells it from the name of a file: no scheme, `www.` or two slashes before it and no path after it, as in
 * `README.md` or `example.com`.
 * @param {string} words
 * @param {string} address
 */
export function misleads(words, address) {
  const host = hostOf(address);
  return REORDERS.test(words) || hostsIn(words.replace(UNSEEN, '')).some((named) => hostOf(`https://${named}`) !== host);
}
