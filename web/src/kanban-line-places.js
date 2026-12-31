// @ts-check
/**
 * Which line of a file, as it is now, something is about that was said on the file as it was then: by the
 * text the line had, and by how far it can have moved.
 */

/** @typedef {import('./kanban-diff.js').Line} Line */

/** The side of a line: as the file was before the change, or as it is now. @typedef {'old' | 'now'} Side */

/**
 * What is at a line: the line as it stood, which is `null` for what is about the whole file.
 * @typedef {{ path: string, side: Side, quote: string, line: number | null }} AtLine
 */

/** How many lines away a line is still taken for the one a remark was written on. */
const NEAR = 30;

/** How many characters tell a line from the others wherever it stands: a bracket alone does not. */
const TELLING = 12;

/** The side something is said of a line on: a removed one is only as it was. @param {Line} line @returns {Side} */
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

/**
 * A line in words.
 * @param {{ side: Side, line: number, asReviewed?: boolean }} at `asReviewed` when the number is the one a reviewer
 *   saw, maybe in an earlier commit
 */
export const lineWords = ({ side, line, asReviewed = false }) => {
  const number = `${side === 'old' ? 'removed line' : 'line'} ${line}`;
  return asReviewed ? `${number} as the reviewer saw it, which may be elsewhere now or gone` : number;
};
