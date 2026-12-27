// @ts-check
/**
 * What a program printed, as people read it: the parts of it that were read, put together; its text
 * without what a terminal takes for orders; where the words are that somebody looks for; and which of the
 * outputs of a run to show first. Pure: nothing here reads or draws.
 */

/** @typedef {import('./kanban-machine-answer.js').Output} Output */
/** @typedef {import('./kanban-machine-answer.js').OutputPart} OutputPart */

/**
 * The parts of one output that were read, in their order and with nothing missing between two of them.
 * @typedef {{ number: number, parts: readonly OutputPart[] }} Held
 */

/** How large a part grows by what is printed after it before the next one begins, in bytes. */
const JOINED = 64 * 1024;

/** How many places of the words that are looked for are told, the last ones. */
const MOST_PLACES = 2000;

/** Where what is held begins, in bytes from the beginning of the output. @param {Held} held */
export const beginsAt = ({ parts }) => parts[0]?.from ?? 0;

/** Where it ends. @param {Held} held */
export const endsAt = ({ parts }) => parts.at(-1)?.to ?? 0;

/** The parts with the one that comes right after them. @param {readonly OutputPart[]} parts @param {OutputPart} next */
function withNext(parts, next) {
  const last = parts.at(-1);
  return last === undefined || last.to - last.from >= JOINED
    ? [...parts, next]
    : [...parts.slice(0, -1), { ...last, to: next.to, text: last.text + next.text }];
}

/**
 * What is held once `part` was read: it joins what it touches, and stands alone otherwise. The oldest
 * parts leave when more was printed since than is kept.
 * @param {Held | null} held
 * @param {OutputPart} part
 * @param {number} kept how much that is, in bytes
 * @returns {Held}
 */
export function heldWith(held, part, kept) {
  if (held !== null && held.number === part.number) {
    if (part.from === endsAt(held)) {
      if (part.to === part.from) {
        return held;
      }
      const parts = withNext(held.parts, part);
      const first = parts.findIndex(({ from }) => part.to - from <= kept);
      return { ...held, parts: parts.slice(first === -1 ? parts.length - 1 : first) };
    }
    if (part.to === beginsAt(held)) {
      return { ...held, parts: [part, ...held.parts] };
    }
  }
  return { number: part.number, parts: [part] };
}

/**
 * What a terminal takes for orders: colours, moves of the cursor, titles and links, and one that the end
 * of the text cut off.
 */
const ORDERS = /\u001b(?:\[[0-?]*[ -/]*(?:[@-~]|$)|\][^\u0007\u001b]*(?:\u0007|\u001b\\|$)|[PX^_][^\u001b]*(?:\u001b\\|$)|[ -/]*(?:[0-~]|$))/g;

/** The signs that no reader sees; the end of a line and the tabulator are none of them. */
const UNSEEN = /[\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f]/g;

/** A line as a terminal shows it in the end: what is printed after a return stands over what was there. @param {string} line */
function lastSeen(line) {
  let end = line.length;
  while (line[end - 1] === '\r') {
    end -= 1;
  }
  return line.slice(line.lastIndexOf('\r', end - 1) + 1, end);
}

/** What a program printed, as text and nothing else. @param {string} printed */
export const plainText = (printed) => printed.replace(ORDERS, '').split('\n').map((line) => (line.includes('\r') ? lastSeen(line) : line)).join('\n').replace(UNSEEN, '');

/** Whole lines of an output, and the place they begin near, by which they are known. @typedef {{ from: number, text: string }} Piece */

/**
 * What is held, in pieces of whole lines. What is printed later, or read of before, leaves the pieces
 * between as they are.
 * @param {Held} held
 * @returns {readonly Piece[]}
 */
export function piecesOf({ parts }) {
  let begun = '';
  return parts.flatMap(({ from, text }, at) => {
    const printed = begun + text;
    const end = at === parts.length - 1 ? printed.length : printed.lastIndexOf('\n') + 1;
    begun = printed.slice(end);
    return end === 0 ? [] : [{ from, text: plainText(printed.slice(0, end)) }];
  });
}

/** The text of the pieces. @param {readonly Piece[]} pieces */
export const textOf = (pieces) => pieces.map(({ text }) => text).join('');

/** @param {string} words */
const literally = (words) => words.replace(/[\\^$.*+?()[\]{}|]/g, '\\$&');

/** Where words stand: in which piece, and from which of its letters to which. @typedef {{ piece: number, from: number, to: number }} Place */

/**
 * Where the words are that somebody looks for, whatever their case, and whether there are more places
 * before those that are told.
 * @param {readonly Piece[]} pieces
 * @param {string} words
 * @returns {{ places: readonly Place[], more: boolean }}
 */
export function placesOf(pieces, words) {
  /** @type {Place[]} */
  let places = [];
  if (words === '') {
    return { places, more: false };
  }
  const looked = new RegExp(literally(words), 'giu');
  for (let at = pieces.length - 1; at >= 0 && places.length <= MOST_PLACES; at -= 1) {
    const { from: piece = 0, text = '' } = pieces[at] ?? {};
    const inside = Array.from(text.matchAll(looked), ({ index, 0: found }) => ({ piece, from: index, to: index + found.length }));
    places = [...inside, ...places];
  }
  return { places: places.slice(-MOST_PLACES), more: places.length > MOST_PLACES };
}

/** The ends after which somebody wants to know why. @type {ReadonlySet<Output['end']>} */
const BAD = new Set(/** @type {const} */ (['failed', 'unexpected_pass', 'disturbed', 'out_of_time']));

/** Whether a program came to a bad end. @param {Pick<Output, 'end'>} output */
export const isBad = ({ end }) => BAD.has(end);

/**
 * The output to show when nobody chose one: of the program at work; when none is, the last one of the
 * last round that came to a bad end; and otherwise the last.
 * @param {readonly Output[]} outputs
 * @returns {Output | null}
 */
export function firstToShow(outputs) {
  const last = outputs.at(-1) ?? null;
  const working = outputs.filter(({ end, stream }) => end === null && stream !== 'err').at(-1);
  return working ?? outputs.filter((one) => one.round === last?.round && isBad(one)).at(-1) ?? last;
}

/**
 * The outputs by the round of work they belong to, in their order.
 * @param {readonly Output[]} outputs
 * @returns {ReadonlyMap<number, readonly Output[]>}
 */
export function byRound(outputs) {
  /** @type {Map<number, Output[]>} */
  const rounds = new Map();
  for (const one of outputs) {
    rounds.set(one.round, [...(rounds.get(one.round) ?? []), one]);
  }
  return rounds;
}
