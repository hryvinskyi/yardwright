// @ts-check
/**
 * What a person remarks on lines a run changed, before they send it to the agent: which line each
 * remark is about once the run changed the file again, and the message they make together.
 */

import { shortCommit } from './kanban-changes.js';

/** @typedef {import('./kanban-diff.js').Line} Line */

/** The side of a line: as the file was before the change, or as it is now. @typedef {'old' | 'now'} Side */

/**
 * A remark on a line, with the commit and the text of the line it was written about. One made from a
 * conversation whose line is not in sight is on the line `asReviewed`: its number is the one a reviewer
 * saw, maybe in an earlier commit.
 * @typedef {{ path: string, side: Side, line: number, quote: string, text: string, commit: string, asReviewed?: boolean }} Remark
 */

/**
 * The remarks as they were said last, while it is not known whether the server has them: the key they
 * went under, the whole message, and the key of the words it takes the place of, if any.
 * @typedef {{ key: string, text: string, insteadOf: string }} Going
 */

/** What is kept of the remarks on a run. @typedef {{ remarks: readonly Remark[], going: Going | null }} Kept */

/** What is at a line: the line as it stood, which is `null` for what is about the whole file. @typedef {Pick<Remark, 'path' | 'side' | 'quote'> & { line: number | null }} AtLine */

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

/** Tells the line of a remark from every other. @param {Omit<Remark, 'text'>} remark */
export const lineKey = ({ path, side, line, commit, asReviewed = false }) => `${path} ${side} ${line} ${commit} ${asReviewed}`;

/** Whether two remarks are about one line. @param {Remark} one @param {Remark} other */
export const isSameLine = (one, other) => lineKey(one) === lineKey(other);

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

/** The line of a remark, in words. @param {Pick<Remark, 'side' | 'line' | 'asReviewed'>} remark */
export const lineWords = ({ side, line, asReviewed = false }) => {
  const number = `${side === 'old' ? 'removed line' : 'line'} ${line}`;
  return asReviewed ? `${number} as the reviewer saw it, which may be elsewhere now or gone` : number;
};

/** What stands in place of a character that is not printed, which no message can hold. */
const UNPRINTED = '\u{FFFD}';

/** A text as a message can hold it. @param {string} text */
export const printed = (text) => text.replace(/[^\P{Cc}\n\t]/gu, UNPRINTED);

/** A place in a file, in one line. @param {string} path @param {string} line in words */
export const placeWords = (path, line) => `${path.replace(/\p{Cc}/gu, UNPRINTED)}, ${line}`;

/** @param {string} text */
function quoted(text) {
  const characters = Array.from(text.trim());
  return characters.length > MOST_QUOTED ? `${characters.slice(0, MOST_QUOTED).join('')}…` : characters.join('');
}

/**
 * The remarks as one message to the agent, by commit, then as the files are listed and the lines stand.
 * @param {readonly Remark[]} remarks
 * @param {readonly string[]} paths the changed files in their order
 * @returns {string}
 */
export function messageOf(remarks, paths) {
  /** @param {Remark} remark */
  const place = ({ path }) => {
    const at = paths.indexOf(path);
    return at === -1 ? paths.length : at;
  };
  const commits = [...new Set(remarks.map(({ commit }) => commit))];
  return printed(commits.map((commit) => [
    `Remarks on what you changed, as of the commit ${shortCommit(commit)}:`,
    ...remarks
      .filter((remark) => remark.commit === commit)
      .sort((one, other) => place(one) - place(other) || one.path.localeCompare(other.path) || one.line - other.line)
      .map((remark) => [
        placeWords(remark.path, lineWords(remark)),
        ...(quoted(remark.quote) === '' ? [] : [`> ${quoted(remark.quote)}`]),
        remark.text.trim(),
      ].join('\n')),
  ].join('\n\n')).join('\n\n'));
}

/** @param {unknown} value @returns {value is Remark} */
function isRemark(value) {
  if (typeof value !== 'object' || value === null) {
    return false;
  }
  const { path, side, line, quote, text, commit, asReviewed = false } = /** @type {Readonly<Record<string, unknown>>} */ (value);
  return [path, quote, text, commit].every((word) => typeof word === 'string') && (side === 'old' || side === 'now')
    && Number.isInteger(line) && typeof asReviewed === 'boolean';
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
    return { remarks: Array.isArray(remarks) ? remarks.filter(isRemark) : [], going: goingIn(going) };
  } catch {
    return { remarks: [], going: null };
  }
}
