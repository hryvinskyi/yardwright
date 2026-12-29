// @ts-check
/**
 * The marks and the links in a line of typed words: code, bold, italic and struck words, words with
 * an address, and what the server linked. What is not understood stays as typed. An address leads
 * out of this service or is no link, and no line makes the reading slow. Pure: it draws nothing.
 */

/** @typedef {import('./kanban-references.js').Link} Link */

/**
 * A part of a line of words.
 * @typedef {{ kind: 'text', text: string }
 *   | { kind: 'link', link: Link, spans: readonly Span[] }
 *   | { kind: Mark, spans: readonly Span[] }} Span
 */

/** @typedef {'strong' | 'emphasis' | 'struck' | 'code'} Mark */

/** A place in a text. @typedef {{ from: number, to: number }} Range */

/** What the server linked in a text, and its words as the server cut them. @typedef {Range & { words: string, link: Link }} Found */

/** The two signs of a mark or a link, and the address of a link. @typedef {{ open: Range, close: Range } & ({ kind: Mark } | { kind: 'link', address: string })} Pair */

/** One sign of a pair. @typedef {Range & { pair: Pair, opens: boolean }} Edge */

/** A sign that waits for its end: what is left of it, and the link whose words it stands in. @typedef {{ from: number, left: string, link: Pair | undefined }} Opener */

/** @typedef {'*' | '**' | '~~'} Sign */

/** @type {Readonly<Record<Sign, Mark>>} */
const KIND_OF = Object.freeze({ '*': 'emphasis', '**': 'strong', '~~': 'struck' });

/** The marks each run of signs may stand for, the inner one first. Any other run is no mark. @type {ReadonlyMap<string, readonly Sign[]>} */
const MARKS_OF = new Map([['*', ['*']], ['**', ['**']], ['***', ['**', '*']], ['~~', ['~~']]]);

/** What an address gives back to the sentence when it ends, as the server has it. */
const ENDINGS = new Set('.,;:!?\'"');
const BRACKETS = Object.freeze([['(', ')'], ['[', ']'], ['{', '}']]);

const WEB = /^https?:\/\//i;

/** @param {string | undefined} character */
const isInk = (character) => character !== undefined && /\S/.test(character);

/** @param {string} text */
const isBlank = (text) => !/\S/.test(text);

/**
 * A text of the same length where what lies in the ranges is covered, so that no sign is found in it.
 * @param {string} text
 * @param {readonly Range[]} ranges in their order
 * @returns {string}
 */
function covered(text, ranges) {
  let done = 0;
  const parts = ranges.map(({ from, to }) => {
    const part = text.slice(done, from) + 'x'.repeat(to - from);
    done = to;
    return part;
  });
  return parts.join('') + text.slice(done);
}

/** @param {readonly Pair[]} pairs @returns {Edge[]} */
const edgesOf = (pairs) => pairs
  .flatMap((pair) => [{ ...pair.open, pair, opens: true }, { ...pair.close, pair, opens: false }])
  .sort((one, other) => one.from - other.from);

/**
 * Whether an address may be a link: a web address, without spaces, that a browser can read.
 * @param {string} address
 */
const isWebAddress = (address) => WEB.test(address) && !/\s|\]\(/.test(address) && URL.canParse(address);

/**
 * An address without what belongs to the sentence around it.
 * @param {string} address
 * @returns {string}
 */
function withoutEnding(address) {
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
 * The code in a line of words. It holds no other mark, so it is found first.
 * @param {string} text
 * @returns {Pair[]}
 */
function codesIn(text) {
  const runs = Array.from(text.matchAll(/`+/g), ({ 0: run, index }) => ({ from: index, to: index + run.length }));
  /** A longer fence may stand apart from the backquote it holds. @param {number} length @param {number} next @param {number} step */
  const touches = (length, next, step) => isInk(text[next]) || (length > 1 && text[next] === ' ' && isInk(text[next + step]));

  /** @type {Map<number, number>} */
  const nearest = new Map();
  const ends = runs.map(() => -1);
  for (let at = runs.length - 1; at >= 0; at -= 1) {
    const { from, to } = runs[at] ?? { from: 0, to: 0 };
    ends[at] = touches(to - from, to, 1) ? nearest.get(to - from) ?? -1 : -1;
    if (touches(to - from, from - 1, -1)) {
      nearest.set(to - from, at);
    }
  }

  /** @type {Pair[]} */
  const codes = [];
  let free = 0;
  runs.forEach((open, at) => {
    const end = ends[at] ?? -1;
    const close = runs[end];
    if (at < free || close === undefined) {
      return;
    }
    const pad = text[open.to] === ' ' && text[close.from - 1] === ' ' && close.from - open.to > 2 ? 1 : 0;
    codes.push({ kind: 'code', open: { from: open.from, to: open.to + pad }, close: { from: close.from - pad, to: close.to } });
    free = end + 1;
  });
  return codes;
}

/**
 * The words with an address in a line, `[words](address)`. No link lies in another.
 * @param {string} text
 * @param {string} open the text with its code covered
 * @returns {Extract<Pair, { kind: 'link' }>[]}
 */
function linksIn(text, open) {
  /** Where each bracket is closed, before the next space. @type {Map<number, number>} */
  const closed = new Map();
  /** @type {number[]} */
  const round = [];
  for (const { 0: sign, index } of open.matchAll(/[()]|\s+/g)) {
    if (sign === '(') {
      round.push(index);
    } else if (sign === ')') {
      closed.set(round.pop() ?? -1, index);
    } else {
      round.length = 0;
    }
  }

  /** @type {Extract<Pair, { kind: 'link' }>[]} */
  const links = [];
  /** @type {number[]} */
  const square = [];
  let free = 0;
  for (const { 0: sign, index } of open.matchAll(/[[\]]/g)) {
    if (index < free) {
      continue;
    }
    if (sign === '[') {
      square.push(index);
      continue;
    }
    const start = square.pop();
    const end = closed.get(index + 1);
    if (start === undefined || end === undefined) {
      continue;
    }
    const picture = start > free && open[start - 1] === '!';
    const address = text.slice(index + 2, end);
    if (isWebAddress(address) && (picture || !isBlank(text.slice(start + 1, index)))) {
      links.push({ kind: 'link', address, open: { from: picture ? start - 1 : start, to: start + 1 }, close: { from: index, to: end + 1 } });
      square.length = 0;
      free = end + 1;
    }
  }
  return links;
}

/**
 * The other marks in a line. One opens before a word and closes after one, and it does not cross the
 * words of a link. In an address the server found signs are its own, but those that close a mark
 * around it: what follows them is then no letter, no digit and no path.
 * @param {string} open the text with its code and the addresses of its links covered
 * @param {readonly Pair[]} links
 * @param {readonly Range[]} addresses
 * @returns {Pair[]}
 */
function marksIn(open, links, addresses) {
  /** @type {Pair[]} */
  const pairs = [];
  /** @type {Opener[]} */
  const openers = [];
  /** The places in `openers` of those that wait for each mark. @type {Record<Sign, number[]>} */
  const waiting = { '*': [], '**': [], '~~': [] };

  /** @param {number} count */
  const keep = (count) => {
    openers.length = count;
    for (const places of Object.values(waiting)) {
      while ((places.at(-1) ?? -1) >= count) {
        places.pop();
      }
    }
  };

  /** The innermost mark that a run closes. @param {string} run @param {Pair | undefined} link */
  const closedBy = (run, link) => {
    /** @type {{ mark: Sign, place: number, opener: Opener } | null} */
    let inner = null;
    for (const mark of MARKS_OF.get(run) ?? []) {
      const place = waiting[mark].at(-1) ?? -1;
      const opener = openers[place];
      if (opener !== undefined && opener.link === link && place > (inner?.place ?? -1)) {
        inner = { mark, place, opener };
      }
    }
    return inner;
  };

  let nextLink = 0;
  let nextAddress = 0;
  for (const { 0: run, index } of open.matchAll(/\*+|~+/g)) {
    if (!MARKS_OF.has(run)) {
      continue;
    }
    while ((links[nextLink]?.close.from ?? Infinity) <= index) {
      nextLink += 1;
    }
    const link = (links[nextLink]?.open.from ?? Infinity) < index ? links[nextLink] : undefined;
    for (let last = openers.at(-1); last?.link !== undefined && last.link !== link; last = openers.at(-1)) {
      keep(openers.length - 1);
    }
    while ((addresses[nextAddress]?.to ?? Infinity) <= index) {
      nextAddress += 1;
    }
    let inAddress = (addresses[nextAddress]?.from ?? Infinity) < index;

    const after = open[index + run.length];
    let left = run;
    let from = index;
    if (isInk(open[index - 1]) && !(inAddress && /[\p{L}\p{N}/]/u.test(after ?? ''))) {
      for (let found = closedBy(left, link); found !== null; found = closedBy(left, link)) {
        const { mark, place, opener } = found;
        const { length } = mark;
        opener.left = opener.left.slice(length);
        const start = opener.from + opener.left.length;
        pairs.push({ kind: KIND_OF[mark], open: { from: start, to: start + length }, close: { from, to: from + length } });
        keep(place + 1);
        waiting[mark].pop();
        if (opener.left === '') {
          keep(place);
        }
        left = left.slice(length);
        from += length;
        if (inAddress) {
          inAddress = false;
          nextAddress += 1;
        }
      }
    }
    if (left !== '' && !inAddress && isInk(after)) {
      openers.push({ from, left, link });
      MARKS_OF.get(left)?.forEach((mark) => waiting[mark].push(openers.length - 1));
    }
  }
  return pairs;
}

/** Whether the words the server linked are the address itself. @param {Found} found */
const isAddress = ({ words }) => WEB.test(words);

/**
 * The parts of what the server linked that may be links. It takes an address up to the next space, so
 * one it found may hold a backquote, or the words of a link and the address after them.
 * @param {string} text
 * @param {Found} found
 * @returns {Found[]}
 */
function partsOf(text, found) {
  if (!isAddress(found)) {
    return [found];
  }
  /** @type {Found[]} */
  const parts = [];
  let from = found.from;
  for (const part of text.slice(found.from, found.to).split(/(`|\]\()/)) {
    const start = part.search(/https?:\/\//i);
    if (start >= 0) {
      parts.push({ ...found, from: from + start, to: from + part.length });
    }
    from += part.length;
  }
  return parts;
}

/**
 * What the server linked, up to the next sign of a mark; without what begins inside such a sign,
 * which is where the address of a link stands.
 * @param {readonly Found[]} all
 * @param {readonly Edge[]} edges
 * @returns {Found[]}
 */
function upToEdges(all, edges) {
  let next = 0;
  return all.flatMap((found) => {
    while ((edges[next]?.from ?? Infinity) <= found.from) {
      next += 1;
    }
    const inside = (edges[next - 1]?.to ?? 0) > found.from;
    return inside ? [] : [{ ...found, to: Math.min(found.to, edges[next]?.from ?? Infinity) }];
  });
}

/**
 * The link of what the server found: its own, or a shorter one when marks were cut off the address.
 * @param {string} text
 * @param {Found} found
 * @returns {(Range & { link: Link })[]}
 */
function linkOf(text, found) {
  const { from, to, words, link } = found;
  const left = text.slice(from, to);
  if (!isAddress(found) || left === words) {
    return [{ from, to, link }];
  }
  const address = withoutEnding(left);
  return isWebAddress(address) ? [{ from, to: from + address.length, link: { ...link, href: address } }] : [];
}

/** @param {readonly Span[]} spans @returns {string} */
const wordsOf = (spans) => spans.map((span) => (span.kind === 'text' ? span.text : wordsOf(span.spans))).join('');

/**
 * Whether the words of a link begin with an address of another host than the one it leads to. A sign
 * before that address, which may be one that nobody sees, does not hide it.
 * @param {string} words
 * @param {string} address
 */
function misleads(words, address) {
  const [, named] = /^[^\p{L}\p{N}]*((?:https?:\/\/|www\.)\S*)/iu.exec(words) ?? [];
  if (named === undefined) {
    return false;
  }
  const claimed = WEB.test(named) ? named : `https://${named}`;
  return !URL.canParse(claimed) || new URL(claimed).host !== new URL(address).host;
}

/** @param {Pair} pair @param {readonly Span[]} spans @returns {Span} */
function spanOf(pair, spans) {
  if (pair.kind !== 'link') {
    return { kind: pair.kind, spans };
  }
  const { address } = pair;
  const words = wordsOf(spans);
  const own = !isBlank(words) && !misleads(words, address);
  return { kind: 'link', link: { href: address, outside: true }, spans: own ? spans : [{ kind: 'text', text: address }] };
}

/**
 * The spans of a line of words. A pair too deep is left in the text; in the words of a link nothing
 * else is a link.
 * @param {string} text
 * @param {readonly Edge[]} edges
 * @param {readonly (Range & { link: Link })[]} links what the server linked
 * @param {number} room
 * @returns {readonly Span[]}
 */
function spansOf(text, edges, links, room) {
  /** @typedef {{ spans: Span[], around: Frame | null, depth: number, linked: boolean }} Frame */
  /** @type {Frame} */
  let frame = { spans: [], around: null, depth: 0, linked: false };
  /** @type {Set<Pair>} */
  const flat = new Set();
  let done = 0;
  let next = 0;

  /** @param {number} from @param {number} to */
  const say = (from, to) => {
    const last = frame.spans.at(-1);
    if (last?.kind === 'text') {
      last.text += text.slice(from, to);
    } else if (from < to) {
      frame.spans.push({ kind: 'text', text: text.slice(from, to) });
    }
  };

  /** @param {number} end */
  const sayUpTo = (end) => {
    for (let found = links[next]; found !== undefined && found.from < end; found = links[next]) {
      next += 1;
      if (found.from >= done && !frame.linked) {
        say(done, found.from);
        frame.spans.push({ kind: 'link', link: found.link, spans: [{ kind: 'text', text: text.slice(found.from, found.to) }] });
        done = found.to;
      }
    }
    say(done, end);
  };

  for (const { from, to, pair, opens } of edges) {
    const isLink = pair.kind === 'link';
    if (opens && !isLink && frame.depth >= room) {
      flat.add(pair);
    }
    if (flat.has(pair)) {
      continue;
    }
    sayUpTo(from);
    done = to;
    if (opens) {
      frame = { spans: [], around: frame, depth: frame.depth + (isLink ? 0 : 1), linked: frame.linked || isLink };
    } else if (frame.around !== null) {
      frame.around.spans.push(spanOf(pair, frame.spans));
      frame = frame.around;
    }
  }
  sayUpTo(text.length);
  return frame.spans;
}

/**
 * A line of words, or lines that belong together, with their marks and links.
 * @param {string} text
 * @param {readonly Found[]} found what the server linked, in its order
 * @param {number} room how deep marks may lie here; deeper ones are shown as typed
 * @returns {readonly Span[]}
 */
export function spansIn(text, found, room) {
  const readable = covered(text, found.filter((one) => !isAddress(one)));
  const codes = codesIn(readable);
  const uncoded = covered(readable, codes.map(({ open, close }) => ({ from: open.from, to: close.to })));
  const links = linksIn(text, uncoded);
  const parts = upToEdges(found.flatMap((one) => partsOf(text, one)), edgesOf([...codes, ...links]));
  const marks = marksIn(covered(uncoded, links.map(({ close }) => close)), links, parts.filter(isAddress));
  const edges = edgesOf([...codes, ...links, ...marks]);
  return spansOf(text, edges, upToEdges(parts, edges).flatMap((one) => linkOf(text, one)), room);
}
