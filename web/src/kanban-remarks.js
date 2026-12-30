// @ts-check
/**
 * What a person remarks on the work of a run, before they send it to the agent: on a line it changed, on a
 * point of its story, or on a picture there. Which line a remark is about once the run changed the file
 * again, and the message they all make together.
 */

import { shortCommit } from './kanban-changes.js';
import { PART_NAMES, isRemarkable } from './kanban-story.js';

/** @typedef {import('./kanban-diff.js').Line} Line */

/** The side of a line: as the file was before the change, or as it is now. @typedef {'old' | 'now'} Side */

/**
 * A line, with the commit and the text it had when somebody remarked on it. One made from a conversation
 * whose line is not in sight is the line `asReviewed`: its number is the one a reviewer saw, maybe in an
 * earlier commit.
 * @typedef {{ kind: 'line', path: string, side: Side, line: number, quote: string, commit: string, asReviewed?: boolean }} OnLine
 */

/**
 * A point of the story, by its part and its number among the points of that, where it has several, with its
 * text. The story names no commit: `commit` is what the run had changed up to then, `null` while that is not
 * known.
 * @typedef {{ kind: 'point', part: import('./kanban-story.js').Remarkable, nth: number | null, quote: string, commit: string | null }} OnPoint
 */

/**
 * A picture of the story, by the view it shows and its side, with the commit it was made of.
 * @typedef {{ kind: 'picture', view: string, side: import('./kanban-story.js').SideName, caption: string, commit: string }} OnPicture
 */

/** What a remark is about. @typedef {OnLine | OnPoint | OnPicture} Place */

/** @template {Place} [P=Place] @typedef {P & { text: string }} Remark */

/**
 * The remarks as they were said last, while it is not known whether the server has them: the key they
 * went under, the whole message, and the key of the words it takes the place of, if any.
 * @typedef {{ key: string, text: string, insteadOf: string }} Going
 */

/** What is kept of the remarks on a run. @typedef {{ remarks: readonly Remark[], going: Going | null }} Kept */

/** What is at a line: the line as it stood, which is `null` for what is about the whole file. @typedef {Pick<OnLine, 'path' | 'side' | 'quote'> & { line: number | null }} AtLine */

/** The most of a line that is quoted, in characters. */
const MOST_QUOTED = 200;

/** How many lines away a line is still taken for the one a remark was written on. */
const NEAR = 30;

/** How many characters tell a line from the others wherever it stands: a bracket alone does not. */
const TELLING = 12;

/** The side a line is remarked on: a removed one is only as it was. @param {Line} line @returns {Side} */
export const sideOf = (line) => (line.kind === 'removed' ? 'old' : 'now');

/** @param {Line} line @param {Side} side */
const numberOn = (line, side) => (side === 'old' ? line.old : line.now);

/**
 * The line something is about, in the file as it is now: the one with its text that is nearest to where
 * it stood. One far from there is it only when no other line has that text, and the text is no mere
 * bracket. None when there is no such line any more.
 * @param {AtLine} remark
 * @param {readonly Line[]} lines the lines of its file
 * @returns {Line | null}
 */
export function lineOf(remark, lines) {
  const { line: stood } = remark;
  if (stood === null) {
    return null;
  }
  const alike = lines.flatMap((line) => {
    const at = numberOn(line, remark.side);
    return at !== null && sideOf(line) === remark.side && line.text === remark.quote
      ? [{ line, away: Math.abs(at - stood) }]
      : [];
  });
  const nearest = alike.reduce((best, one) => (one.away < best.away ? one : best), alike[0] ?? { line: null, away: 0 });
  const isTelling = alike.length === 1 && remark.quote.trim().length >= TELLING;
  return nearest.away <= NEAR || isTelling ? nearest.line : null;
}

/**
 * What is said on a file by the line each is about, and that whose line is not among the ones shown.
 * @template {AtLine} T
 * @param {readonly T[]} remarks what is said on the file
 * @param {readonly Line[]} lines
 * @returns {{ on: ReadonlyMap<Line, readonly T[]>, apart: readonly T[] }}
 */
export function placed(remarks, lines) {
  /** @type {Map<Line, T[]>} */
  const on = new Map();
  /** @type {T[]} */
  const apart = [];
  for (const remark of remarks) {
    const line = lineOf(remark, lines);
    if (line === null) {
      apart.push(remark);
    } else {
      on.set(line, [...(on.get(line) ?? []), remark]);
    }
  }
  return { on, apart };
}

/** The line of a remark, in words. @param {Pick<OnLine, 'side' | 'line' | 'asReviewed'>} remark */
export const lineWords = ({ side, line, asReviewed = false }) => {
  const number = `${side === 'old' ? 'removed line' : 'line'} ${line}`;
  return asReviewed ? `${number} as the reviewer saw it, which may be elsewhere now or gone` : number;
};

/** What stands in place of a character that is not printed, which no message can hold. */
const UNPRINTED = '\u{FFFD}';

/** A text as a message can hold it. @param {string} text */
export const printed = (text) => text.replace(/[^\P{Cc}\n\t]/gu, UNPRINTED);

/** @param {string} text */
const onOneLine = (text) => text.replace(/\p{Cc}/gu, UNPRINTED);

/** A place in a file, in one line. @param {string} path @param {string} line in words */
export const placeWords = (path, line) => `${onOneLine(path)}, ${line}`;

/** @param {string} text */
function quoted(text) {
  const characters = Array.from(text.trim());
  return characters.length > MOST_QUOTED ? `${characters.slice(0, MOST_QUOTED).join('')}…` : characters.join('');
}

/** @typedef {Readonly<Record<string, unknown>>} Raw */

/** @param {unknown} value @returns {value is number} */
const isWhole = (value) => Number.isInteger(value);

/** @param {unknown} value @returns {value is import('./kanban-story.js').SideName} */
const isSideName = (value) => value === 'before' || value === 'after';

/**
 * What is done with a remark by what it is about.
 * @template {Place} P
 * @typedef {object} Kind
 * @property {(place: P) => string} key tells it from every other place
 * @property {(place: P, paths: readonly string[]) => readonly (number | string)[]} order where it comes among
 *   the others, the first difference deciding; `paths` are the changed files in their order
 * @property {(place: P) => string} called what a person knows it by
 * @property {(place: P) => string} where the same for the agent
 * @property {(place: P) => string} quote what stood there; `''` when that is no text
 * @property {(raw: Raw) => P | null} read the place a browser kept; `null` when it lacks a part of one
 */

/** @type {{ readonly [K in Place['kind']]: Kind<Extract<Place, { kind: K }>> }} */
const KINDS = Object.freeze({
  point: {
    key: ({ part, quote }) => `${part} ${quote}`,
    order: ({ part, nth }) => [0, Object.keys(PART_NAMES).indexOf(part), nth ?? 0],
    called: ({ part, nth }) => (nth === null ? PART_NAMES[part] : `${PART_NAMES[part]}, point ${nth}`),
    where: (place) => `The story of your change, ${KINDS.point.called(place)}`,
    quote: ({ quote }) => quote,
    read: ({ part, nth, quote, commit }) => (isRemarkable(part) && (nth === null || isWhole(nth)) && typeof quote === 'string' && (commit === null || typeof commit === 'string')
      ? { kind: 'point', part, nth, quote, commit }
      : null),
  },
  picture: {
    key: ({ view, side, commit }) => `${view} ${side} ${commit}`,
    order: ({ view, side }) => [1, view, side === 'before' ? 0 : 1],
    called: ({ side, caption }) => `${side === 'before' ? 'Before' : 'After'}: ${caption}`,
    where: ({ view, side, caption }) => onOneLine(`The picture “${view}” ${side} the change: ${caption}`),
    quote: () => '',
    read: ({ view, side, caption, commit }) => (typeof view === 'string' && isSideName(side) && typeof caption === 'string' && typeof commit === 'string'
      ? { kind: 'picture', view, side, caption, commit }
      : null),
  },
  line: {
    key: ({ path, side, line, commit, asReviewed = false }) => `${path} ${side} ${line} ${commit} ${asReviewed}`,
    order: ({ path, line }, paths) => [2, paths.includes(path) ? paths.indexOf(path) : paths.length, path, line],
    called: ({ line }) => `line ${line}`,
    where: (place) => placeWords(place.path, lineWords(place)),
    quote: ({ quote }) => quote,
    read: ({ path, side, line, quote, commit, asReviewed = false }) => (typeof path === 'string' && (side === 'old' || side === 'now') && isWhole(line)
      && typeof quote === 'string' && typeof commit === 'string' && typeof asReviewed === 'boolean'
      ? { kind: 'line', path, side, line, quote, commit, ...(asReviewed ? { asReviewed } : {}) }
      : null),
  },
});

/** @template {Place['kind']} K @param {{ readonly kind: K }} place @returns {Kind<Extract<Place, { kind: K }>>} */
const kindOf = ({ kind }) => KINDS[kind];

/** Tells the place of a remark from every other. @param {Place} place */
export const placeKey = (place) => `${place.kind} ${kindOf(place).key(place)}`;

/** Whether two remarks are about one place. @param {Place} one @param {Place} other */
export const isSamePlace = (one, other) => placeKey(one) === placeKey(other);

/** What a person knows the place of a remark by. @param {Place} place */
export const placeCalled = (place) => kindOf(place).called(place);

/** Whether a remark is on a line of what the run changed. @param {Remark} remark @returns {remark is Remark<OnLine>} */
export const isOnLine = (remark) => remark.kind === 'line';

/** Whether a remark is on the story of the run. @param {Remark} remark @returns {remark is Remark<OnPoint | OnPicture>} */
export const isOnStory = (remark) => remark.kind !== 'line';

/**
 * A remark with the commit it is about, where that was not known when it was written.
 * @param {Remark} remark
 * @param {string | null} commit
 * @returns {Remark}
 */
export const dated = (remark, commit) => (remark.kind === 'point' && remark.commit === null ? { ...remark, commit } : remark);

/**
 * Which of two places comes first.
 * @param {readonly (number | string)[]} one
 * @param {readonly (number | string)[]} other
 */
const byOrder = (one, other) => one.reduce((/** @type {number} */ decided, value, at) => {
  const beside = other[at] ?? 0;
  if (decided !== 0) {
    return decided;
  }
  return typeof value === 'number' && typeof beside === 'number' ? value - beside : String(value).localeCompare(String(beside));
}, 0);

/**
 * The remarks as one message to the agent, by commit: those on the story first, then as the files are listed
 * and the lines stand.
 * @param {readonly Remark[]} remarks
 * @param {readonly string[]} paths the changed files in their order
 * @returns {string}
 */
export function messageOf(remarks, paths) {
  const commits = [...new Set(remarks.map(({ commit }) => commit))];
  return printed(commits.map((commit) => [
    commit === null ? 'Remarks on what you changed:' : `Remarks on what you changed, as of the commit ${shortCommit(commit)}:`,
    ...remarks
      .filter((remark) => remark.commit === commit)
      .map((remark) => ({ remark, order: kindOf(remark).order(remark, paths) }))
      .sort((one, other) => byOrder(one.order, other.order))
      .map(({ remark }) => {
        const quote = quoted(kindOf(remark).quote(remark));
        return [kindOf(remark).where(remark), ...(quote === '' ? [] : [`> ${quote}`]), remark.text.trim()].join('\n');
      }),
  ].join('\n\n')).join('\n\n'));
}

/**
 * A remark that a browser kept, or nothing when it is none. One without a kind is on a line.
 * @param {unknown} value
 * @returns {readonly Remark[]}
 */
function remarkIn(value) {
  if (typeof value !== 'object' || value === null) {
    return [];
  }
  const raw = /** @type {Raw} */ (value);
  const { kind = 'line', text } = raw;
  const place = kind === 'line' || kind === 'point' || kind === 'picture' ? KINDS[kind].read(raw) : null;
  return place === null || typeof text !== 'string' ? [] : [{ ...place, text }];
}

/** @param {unknown} value @returns {Going | null} */
function goingIn(value) {
  if (typeof value !== 'object' || value === null) {
    return null;
  }
  const { key, text, insteadOf } = /** @type {Readonly<Record<string, unknown>>} */ (value);
  return typeof key === 'string' && typeof text === 'string' && typeof insteadOf === 'string' ? { key, text, insteadOf } : null;
}

/**
 * What a browser kept of the remarks on a run, without what is none.
 * @param {string | null} text
 * @returns {Kept}
 */
export function keptIn(text) {
  try {
    /** @type {unknown} */
    const read = JSON.parse(text ?? '{}');
    const { remarks, going } = /** @type {Readonly<Record<string, unknown>>} */ (read);
    return { remarks: Array.isArray(remarks) ? remarks.flatMap(remarkIn) : [], going: goingIn(going) };
  } catch {
    return { remarks: [], going: null };
  }
}
