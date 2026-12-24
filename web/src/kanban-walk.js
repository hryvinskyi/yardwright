// @ts-check
/**
 * Going from card to card with the keys: up and down inside a column, left and right to the nearest
 * column that has cards. Pure, over the ids of the cards shown.
 */

/** @type {Readonly<Record<string, readonly [number, number]>>} */
const STEPS = Object.freeze({
  ArrowDown: [0, 1],
  j: [0, 1],
  ArrowUp: [0, -1],
  k: [0, -1],
  ArrowRight: [1, 0],
  l: [1, 0],
  ArrowLeft: [-1, 0],
  h: [-1, 0],
});

/** The keys that go from card to card. */
export const WALK_KEYS = Object.freeze(Object.keys(STEPS));

/**
 * The card a key leads to: from no card, the first one shown; at an edge, the card itself. `null`
 * when no card is shown.
 * @param {readonly (readonly number[])[]} columns the ids of the cards shown, by column
 * @param {number | null} from the card that has the focus
 * @param {string} key
 * @returns {number | null}
 */
export function walkTo(columns, from, key) {
  const filled = columns.filter((column) => column.length > 0);
  const here = filled.findIndex((column) => from !== null && column.includes(from));
  const column = filled[here];
  if (from === null || column === undefined) {
    return filled[0]?.[0] ?? null;
  }
  const [across, along] = STEPS[key] ?? [0, 0];
  const row = column.indexOf(from);
  if (across === 0) {
    return column[row + along] ?? from;
  }
  const beside = filled[here + across];
  return beside === undefined ? from : beside[Math.min(row, beside.length - 1)] ?? from;
}
